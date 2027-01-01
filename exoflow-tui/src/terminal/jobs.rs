//! Session-owned background jobs. UI identifiers are never treated as operating system PIDs.
use super::*;
use exoflow_sdk::{
    ToolContext,
    tools::{JobAction, ToolReport, execute_report},
};
use std::sync::atomic::AtomicU32;

const MAX_RUNNING: usize = 4;
const MAX_RECORDS: usize = 12;
const MAX_LIVE: usize = 128 * 1024;
struct Job {
    key: u64,
    agent_session: Option<String>,
    command: String,
    cwd: PathBuf,
    started: Instant,
    pid: Arc<AtomicU32>,
    stop: CancellationToken,
    worker: tokio::task::JoinHandle<()>,
    output: String,
    finished: Option<(String, u64)>,
}
impl Job {
    fn summary(&self) -> String {
        let pid = self.pid.load(Ordering::Acquire);
        let display_pid = if pid == 0 {
            "–".into()
        } else {
            pid.to_string()
        };
        let (state, ms) = self.finished.clone().unwrap_or_else(|| {
            (
                if self.stop.is_cancelled() {
                    "Stopping"
                } else if pid == 0 {
                    "Starting"
                } else {
                    "Running"
                }
                .into(),
                self.started.elapsed().as_millis() as u64,
            )
        });
        format!(
            "#{}  {state} · PID {display_pid} · {:.1}s · {}",
            self.key,
            ms as f64 / 1000.,
            self.command
        )
    }
}
#[derive(Default)]
pub(super) struct Jobs {
    records: VecDeque<Job>,
    next: u64,
    pending: Option<String>,
    view: Option<u64>,
}
impl Jobs {
    pub fn running(&self) -> usize {
        self.records.iter().filter(|j| j.finished.is_none()).count()
    }
    pub async fn shutdown(&mut self) {
        for job in &self.records {
            job.stop.cancel();
        }
        for mut job in self.records.drain(..) {
            if tokio::time::timeout(Duration::from_secs(2), &mut job.worker)
                .await
                .is_err()
            {
                job.worker.abort();
                let _ = job.worker.await;
            }
        }
    }
}
impl App {
    pub(super) fn jobs_command(&mut self, argument: &str) {
        if let Some(command) = argument
            .strip_prefix("start ")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if self.read_only() {
                self.push_error("Read only · background commands are blocked.".into());
                return;
            }
            if self.jobs.running() >= MAX_RUNNING {
                self.push_error("Four background terminals are already active.".into());
                return;
            }
            if command.len() > 4096 || command.chars().any(char::is_control) {
                self.push_error("Use a single command line of at most 4096 bytes.".into());
                return;
            }
            self.jobs.pending = Some(command.into());
            self.push_info(format!(
                "Run in {}\n$ {}",
                self.cwd.display(),
                access::redact(command)
            ));
            if self.access_mode() == access::Mode::Full {
                self.start_job("Run");
                return;
            }
            self.open_picker(
                PickerKind::JobStart,
                "Run background command?",
                vec!["Cancel".into(), "Run".into()],
                false,
            );
        } else if let Some(id) = argument
            .strip_prefix("stop ")
            .and_then(|v| v.trim_start_matches('#').parse::<u64>().ok())
        {
            if let Some(job) = self
                .jobs
                .records
                .iter()
                .find(|j| j.key == id && j.finished.is_none())
            {
                job.stop.cancel();
                self.status = format!("Stopping job #{id}");
            } else {
                self.push_error("No active ExoFlow job with that ID.".into())
            }
        } else if !argument.is_empty() || self.jobs.records.is_empty() {
            self.push_info("Use /cshell start COMMAND to launch a job, /cshell to inspect or /cshell stop ID to stop it.".into())
        } else {
            self.jobs.view = None;
            let rows = self.jobs.records.iter().rev().map(Job::summary).collect();
            self.open_picker(PickerKind::Jobs, "Background terminals", rows, false)
        }
    }
    pub(super) fn start_job(&mut self, selected: &str) {
        let Some(command) = self.jobs.pending.take() else {
            return;
        };
        if selected == "Run"
            && let Err(error) = self.launch_job(command, None)
        {
            self.push_error(error);
        }
    }

    pub(super) fn agent_job(
        &mut self,
        action: JobAction,
        mode: access::Mode,
    ) -> Result<String, String> {
        if self.read_only() || self.access_mode() != mode {
            return Err("Access mode changed. Retry in the current mode.".into());
        }
        let owned = |job: &&Job| job.agent_session.as_ref() == Some(&self.session_id);
        match action {
            JobAction::Start { command } => {
                let key = self.launch_job(command, Some(self.session_id.clone()))?;
                Ok(format!(
                    "Started job #{key} in /cshell. Check output and verify the service before reporting readiness."
                ))
            }
            JobAction::List {} => {
                let lines = self
                    .jobs
                    .records
                    .iter()
                    .filter(owned)
                    .map(Job::summary)
                    .collect::<Vec<_>>();
                Ok(if lines.is_empty() {
                    "No agent jobs in this conversation.".into()
                } else {
                    access::redact(&lines.join("\n"))
                })
            }
            JobAction::Output { id } | JobAction::Stop { id } => {
                let job = self
                    .jobs
                    .records
                    .iter()
                    .filter(owned)
                    .find(|job| job.key == id)
                    .ok_or("No agent job with this ID in the current conversation. Use list.")?;
                if matches!(action, JobAction::Stop { .. }) {
                    if job.finished.is_some() || job.stop.is_cancelled() {
                        return Err(format!("Job #{id} is already stopped or stopping."));
                    }
                    job.stop.cancel();
                    return Ok(format!(
                        "Stopping job #{id}. Use list to confirm termination."
                    ));
                }
                // Redact before clipping so a partial secret cannot slip through the boundary.
                let log = render::details::sanitize(&job.output);
                let mut start = log.len().saturating_sub(8192);
                while !log.is_char_boundary(start) {
                    start += 1;
                }
                let notice = if start > 0 {
                    "[Recent output only]\n"
                } else {
                    ""
                };
                Ok(format!(
                    "{}\n{notice}{}",
                    access::redact(&job.summary()),
                    &log[start..]
                ))
            }
        }
    }

    fn launch_job(
        &mut self,
        command: String,
        agent_session: Option<String>,
    ) -> Result<u64, String> {
        if !exoflow_sdk::tools::supports_shell() {
            return Err("Background commands are unavailable on this device.".into());
        }
        if self.read_only() {
            return Err("Read only · background commands are blocked.".into());
        }
        if self.jobs.running() >= MAX_RUNNING {
            return Err("Four background terminals are already active.".into());
        }
        if self.jobs.records.len() >= MAX_RECORDS
            && let Some(i) = self.jobs.records.iter().position(|j| j.finished.is_some())
        {
            self.jobs.records.remove(i);
        }
        self.jobs.next += 1;
        let key = self.jobs.next;
        let pid = Arc::new(AtomicU32::new(0));
        let stop = CancellationToken::new();
        let (tx, mut rx) = mpsc::channel::<String>(32);
        let mut ctx = ToolContext {
            cwd: Some(self.cwd.clone()),
            allow_shell: true,
            cancellation: stop.clone(),
            shell_output: Some(tx),
            shell_pid: Some(pid.clone()),
            max_output_bytes: Some(512 * 1024),
            timeout: Some(Duration::from_secs(24 * 3600)),
            ..Default::default()
        };
        let events = self.events_tx.clone();
        let input = json!({"command":command,"timeout":86_400_000});
        let worker = tokio::spawn(async move {
            let mut live = String::new();
            let mut last = Instant::now();
            let run = execute_report("shell", input, Some(&mut ctx));
            tokio::pin!(run);
            let report = loop {
                tokio::select! {
                    biased;
                    result=&mut run=>break result.map_err(|e|e.to_string()),
                    Some(chunk)=rx.recv()=>{
                        append(&mut live,&chunk);
                        if last.elapsed()>=Duration::from_millis(200){
                            super::events::stream(&events,ChatEvent::JobOutput(key,std::mem::take(&mut live))).await;last=Instant::now()
                        }
                    }
                    _=tokio::time::sleep(Duration::from_millis(200)),if !live.is_empty()=>{
                        super::events::stream(&events,ChatEvent::JobOutput(key,std::mem::take(&mut live))).await;last=Instant::now()
                    }
                }
            };
            let _ = events.send(ChatEvent::JobDone(key, report));
        });
        self.jobs.records.push_back(Job {
            key,
            agent_session,
            command: if shell_sensitive(&command) {
                "[sensitive command]".into()
            } else {
                command
            },
            cwd: self.cwd.clone(),
            started: Instant::now(),
            pid,
            stop,
            worker,
            output: String::new(),
            finished: None,
        });
        self.status = format!("Started job #{key} · /cshell");
        Ok(key)
    }
    pub(super) fn job_update(
        &mut self,
        key: u64,
        chunk: String,
        done: Option<Result<ToolReport, String>>,
    ) {
        let Some(job) = self.jobs.records.iter_mut().find(|j| j.key == key) else {
            return;
        };
        if let Some(done) = done {
            let (state, ms) = match done {
                Ok(report) => {
                    job.output = logger::strip_terminal_sequences(&report.output);
                    let code = report
                        .exit_code
                        .map_or_else(String::new, |n| format!(" ({n})"));
                    (format!("{:?}{code}", report.status), report.duration_ms)
                }
                Err(err) => {
                    append(&mut job.output, &format!("\n{err}"));
                    ("Failed".into(), job.started.elapsed().as_millis() as u64)
                }
            };
            job.finished = Some((state.clone(), ms));
            if !self.is_loading {
                self.status = format!("#{key} {state} · /cshell")
            }
        } else {
            append(&mut job.output, &logger::strip_terminal_sequences(&chunk))
        }
        if let Some(p) = self.picker.as_mut() {
            if p.kind == PickerKind::Jobs {
                p.options = self.jobs.records.iter().rev().map(Job::summary).collect()
            } else if p.kind == PickerKind::JobOutput && self.jobs.view == Some(key) {
                let follow = p.selected + 1 >= p.options.len();
                let pos = p.selected;
                self.show_job(key, if follow { None } else { Some(pos) });
            }
        }
    }
    pub(super) fn show_job(&mut self, key: u64, position: Option<usize>) {
        let Some(job) = self.jobs.records.iter().find(|j| j.key == key) else {
            return;
        };
        self.jobs.view = Some(key);
        let mut lines = vec![job.summary(), job.cwd.display().to_string()];
        lines.extend(job.output.lines().take(16384).map(str::to_owned));
        if job.output.lines().nth(16384).is_some() {
            lines.push("[Line display cap reached]".into())
        }
        let end = lines.len().saturating_sub(1);
        self.open_picker(
            PickerKind::JobOutput,
            format!("Job #{key} · /cshell stop {key}"),
            lines,
            false,
        );
        if let Some(p) = self.picker.as_mut() {
            p.selected = position.unwrap_or(end).min(end);
        }
    }
}
fn append(text: &mut String, chunk: &str) {
    text.push_str(chunk);
    if text.len() > MAX_LIVE {
        let mut n = text.len() - MAX_LIVE;
        while !text.is_char_boundary(n) {
            n += 1;
        }
        text.drain(..n);
    }
}
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[tokio::test]
    async fn agent_jobs_are_scoped_redacted_and_cannot_target_manual_commands_or_pids() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        let mode = app.access_mode();
        let manual = app.launch_job("sleep 20".into(), None).unwrap();
        assert!(app.agent_job(JobAction::Stop { id: manual }, mode).is_err());
        assert!(
            app.agent_job(JobAction::Output { id: manual }, mode)
                .is_err()
        );
        assert!(!app.jobs.records[0].stop.is_cancelled());
        app.agent_job(
            JobAction::Start {
                command: "sleep 20".into(),
            },
            mode,
        )
        .unwrap();
        let id = app.jobs.records[1].key;
        app.job_update(
            id,
            format!("{}\napi_key=verysecret\nready", "界".repeat(5000)),
            None,
        );
        let log = app.agent_job(JobAction::Output { id }, mode).unwrap();
        assert!(log.contains("Recent output only") && log.ends_with("ready"));
        assert!(!log.contains("verysecret"));
        assert!(log.len() < 8500);
        assert!(app.agent_job(JobAction::Stop { id: 999999 }, mode).is_err());
        app.plan_mode = true;
        assert!(app.agent_job(JobAction::Stop { id }, mode).is_err());
        app.plan_mode = false;
        app.session_id.push('x');
        assert!(app.agent_job(JobAction::Stop { id }, mode).is_err());
        assert!(app.agent_job(JobAction::Output { id }, mode).is_err());
        assert!(
            !app.agent_job(JobAction::List {}, mode)
                .unwrap()
                .contains("sleep")
        );
        app.jobs.shutdown().await;
    }
    #[tokio::test]
    async fn owned_jobs_report_exit_and_cancel() {
        let mut a = App::new("Ada".into(), None, None, false, false);
        a.jobs_command("start printf ok && exit 7");
        assert_eq!(a.jobs.running(), 0);
        a.handle_picker_select("Run".into());
        a.jobs_command("start sleep 30");
        a.handle_picker_select("Run".into());
        a.jobs_command("stop 9999");
        assert_eq!(a.jobs.running(), 2);
        tokio::time::sleep(Duration::from_millis(70)).await;
        a.jobs_command("stop 2");
        tokio::time::timeout(Duration::from_secs(4), async {
            while a.jobs.running() > 0 {
                let ev = a.events_rx.recv().await.unwrap();
                a.handle_chat_event(ev);
            }
        })
        .await
        .unwrap();
        assert!(a.jobs.records[0].summary().contains("Failed (7)"));
        assert!(a.jobs.records[0].output.contains("ok"));
        assert!(a.jobs.records[1].summary().contains("Cancelled"));
        a.jobs.shutdown().await;
    }
    #[tokio::test]
    async fn full_access_runs_valid_jobs_without_a_second_prompt() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        app.access_command("full");
        app.jobs_command("start printf 'two\nlines'");
        assert_eq!(app.jobs.running(), 0);
        app.jobs_command("start printf two");
        assert!(app.picker.is_none());
        assert_eq!(app.jobs.running(), 1);
        tokio::time::timeout(Duration::from_secs(5), async {
            while app.jobs.running() > 0 {
                let event = app.events_rx.recv().await.unwrap();
                app.handle_chat_event(event);
            }
        })
        .await
        .unwrap();
        assert!(app.jobs.records[0].output.contains("two"));
        app.plan_mode = true;
        app.jobs_command("start printf blocked");
        assert_eq!(app.jobs.records.len(), 1);
        app.jobs.shutdown().await;
    }
    #[test]
    fn capped_tail_preserves_utf8() {
        let mut s = String::new();
        append(&mut s, &"界".repeat(MAX_LIVE));
        assert!(s.len() <= MAX_LIVE && s.ends_with('界'));
    }
}
