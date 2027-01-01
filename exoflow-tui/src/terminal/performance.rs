//! Per-process observations. Unknown counters remain unavailable.
use super::App;
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

static ACTIVE: AtomicUsize = AtomicUsize::new(0);
pub(super) struct Worker;
impl Worker {
    pub fn start() -> Self {
        ACTIVE.fetch_add(1, Ordering::Relaxed);
        Self
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Relaxed);
    }
}
#[derive(Default)]
pub(super) struct Metrics {
    pub history_tokens: u64,
    pub recent_tokens: VecDeque<u64>,
    pub frames: u64,
    pub pressure: bool,
    pub batched: u64,
    pub slow: u64,
    pub last_activity: Option<std::time::Instant>,
    sampled: Option<std::time::Instant>,
    previous_cpu: Option<Duration>,
    cpu: Option<f64>,
    pub last: Duration,
    pub worst: Duration,
    pub first_text: Option<Duration>,
    pub provider_events: u64,
    pub failed: bool,
}
#[cfg(any(target_os = "linux", target_os = "android"))]
fn cpu() -> Option<Duration> {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
    Some(Duration::new(
        t.tv_sec.try_into().ok()?,
        t.tv_nsec.try_into().ok()?,
    ))
}
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn cpu() -> Option<Duration> {
    None
}
impl Metrics {
    pub fn reset_connection(&mut self) {
        self.provider_events = 0;
        self.failed = false;
        self.first_text = None;
    }
    pub fn record_tokens(&mut self, total: u64) {
        if self.recent_tokens.len() >= 24 {
            self.recent_tokens.pop_front();
        }
        self.recent_tokens.push_back(total);
    }
    pub fn workers(&self) -> usize {
        ACTIVE.load(Ordering::Relaxed)
    }
    pub fn cpu_label(&self) -> String {
        self.cpu
            .map_or_else(|| "sampling".into(), |v| format!("{v:.1}%"))
    }
    pub fn first_text_label(&self) -> String {
        self.first_text
            .map_or_else(|| "unavailable".into(), |d| format!("{} ms", d.as_millis()))
    }
    pub fn sample(&mut self) -> bool {
        if self
            .sampled
            .is_some_and(|v| v.elapsed() < Duration::from_secs(2))
        {
            return false;
        }
        let current = cpu();
        if let (Some(start), Some(prev), Some(now)) = (self.sampled, self.previous_cpu, current) {
            self.cpu =
                Some(now.saturating_sub(prev).as_secs_f64() * 100.0 / start.elapsed().as_secs_f64())
        }
        self.previous_cpu = current;
        self.sampled = Some(std::time::Instant::now());
        let low = super::scheduler::slots() == 1;
        let entering = low && !self.pressure;
        self.pressure = low;
        entering
    }
    pub fn record(&mut self, d: Duration) {
        self.frames += 1;
        self.slow += u64::from(d > Duration::from_millis(50));
        self.last = d;
        self.worst = self.worst.max(d);
    }
}
fn memory(data: &str, key: &str) -> String {
    data.lines()
        .find_map(|line| {
            line.strip_prefix(key)?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
        .map_or_else(
            || "unavailable".to_owned(),
            |kb| format!("{:.1} MiB", kb as f64 / 1024.0),
        )
}
pub(super) fn memory_labels() -> (String, String) {
    let info = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    (memory(&info, "VmRSS:"), memory(&info, "VmHWM:"))
}
impl App {
    pub(super) fn provider_name(&self) -> String {
        if self.model.is_empty() {
            "unavailable".to_string()
        } else if let Some(p) = exoflow_sdk::providers::find(&self.model) {
            format!("{} · {:?}", p.name, p.protocol)
        } else if self.model.starts_with("ollama:") {
            "Ollama".to_string()
        } else {
            self.model
                .split_once('/')
                .map(|v| v.0)
                .unwrap_or("Exocore")
                .to_owned()
        }
    }
    pub(super) fn connection(&self) -> &'static str {
        if self.is_loading {
            "turn active"
        } else if self.metrics.failed {
            "last request failed"
        } else if self.metrics.provider_events > 0 {
            "response received"
        } else {
            "unverified"
        }
    }
    pub(super) fn report(&self, kind: &str) -> String {
        let metrics = &self.metrics;
        let provider = self.provider_name();
        let connection = self.connection();
        let mode = if self.plan_mode { "Plan" } else { "Agent" };
        let b = super::context::Budget::new(&self.model, &self.settings, 0);
        let ctx = b.history;
        let window = b.window;
        let source = b.source;
        let count = |v: Option<u64>| v.map_or_else(|| "unavailable".into(), |n| n.to_string());
        let u = self.usage;
        let context = if self.model == "deepseek-free" {
            format!(
                "Context ~{}% · auto-compact at 85% · /compact\nHistory target 12k chars · message limit 20k chars · token cap {ctx}",
                self.context_percent
            )
        } else {
            format!(
                "Context ~{}% of {ctx} token history cap · window {window} ({source})",
                self.context_percent
            )
        };
        let usage = format!(
            "{context}\nConversation {} · session {} tokens\nInput {} · output {}\nCached {} · reasoning {}\nTool traffic ~{} tokens (included)\nProvider quota unavailable{}",
            u.label(),
            self.session_usage.label(),
            count(u.input),
            count(u.output),
            count(u.cached),
            count(u.reasoning),
            u.tool_estimate,
            if u.estimated {
                "\n~ includes estimates at four bytes per token"
            } else {
                ""
            }
        );
        let first = metrics.first_text_label();
        let (rss, peak) = memory_labels();
        let health = format!(
            "Memory {} · peak {}\nDraw {} µs · worst {} µs · {} frames\nFirst visible text {first}\nActive turn {} · subagents {} · queued {}\nShell input {} · background jobs {}\nEnabled plugins {} MCP · {} skills",
            rss,
            peak,
            metrics.last.as_micros(),
            metrics.worst.as_micros(),
            metrics.frames,
            self.is_loading,
            metrics.workers(),
            self.queued.len(),
            if self.shell_input.is_some() {
                "open"
            } else {
                "closed"
            },
            self.jobs.running(),
            self.mcp_count,
            self.active_skill_count
        );
        let cpu = metrics.cpu_label();
        let pending = self.events_rx.len();
        let cache = self.render_cache.rows();
        let elapsed = metrics.last_activity.map_or(0, |t| t.elapsed().as_secs());
        let hint = if pending > 96 {
            "backlog"
        } else if self.is_loading
            && elapsed >= 45
            && self.pending_permission.is_none()
            && self.picker.is_none()
        {
            "no recent activity · check /status or cancel"
        } else if metrics.pressure {
            "low memory · reduced motion and workers"
        } else {
            "no alert"
        };
        let health = format!(
            "{health}\nCPU {cpu} · {} slow frames (>50 ms) · {} updates batched\nCache {cache} rows · {pending} events waiting · side request {}\nMonitor · {hint}",
            metrics.slow,
            metrics.batched,
            self.side.active()
        );
        if kind == "/health" {
            return health;
        }
        if kind == "/doctor" {
            let data = exoflow_sdk::config::data_dir();
            return format!(
                "{health}\nWorkspace readable {}\nData directory {}\nPrivate settings {}\nColor {:?}\nOS {} · {}",
                self.cwd.read_dir().is_ok(),
                data.display(),
                exoflow_sdk::config::config_dir().display(),
                crate::ui::theme::Depth::detect(),
                std::env::consts::OS,
                std::env::consts::ARCH
            );
        }
        let effort = self.effort_status();
        let access = self.access_mode().label();
        format!(
            "ExoFlow {}\nModel: {}\nProvider {provider} · {connection}\nWorkspace {}\nConversation {}\nMode {mode} · access {access} · {effort}\n{usage}\n{health}\nTools {} succeeded · {} failed\nSession {}s",
            env!("CARGO_PKG_VERSION"),
            self.active_model_label(),
            self.cwd.display(),
            self.session_id,
            self.tools_succeeded,
            self.tools_failed,
            self.session_started.elapsed().as_secs()
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_proc() {
        assert_eq!(memory("VmRSS: 2048 kB", "VmRSS:"), "2.0 MiB");
        assert_eq!(memory("", "VmRSS:"), "unavailable");
    }
}
