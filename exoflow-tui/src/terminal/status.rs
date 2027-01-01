//! Read-only status and token panels. Navigation never appends to chat history.
use super::{App, KeyCode, Picker, PickerAction, PickerKind, context::Budget, performance};
use crate::ui::{
    r#box::{fit, gauge, surface, tabs},
    theme::Theme,
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use std::cell::{Cell, OnceCell};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub(super) const HEIGHT: u16 = 16;
const TABS: [&str; 4] = ["Overview", "Configuration", "Session", "Usage"];
const USAGE: usize = 3;

const WEEKS: usize = 12;
const DAYS: usize = WEEKS * 7;
struct Calendar {
    counts: [u16; DAYS],
    weekday: usize,
}
impl Calendar {
    // The timestamp in a native session ID is its creation time. File
    // modification times change on restore, rename and migration.
    fn load() -> Option<Self> {
        let today = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs()
            / 86400;
        let mut grid = Self {
            counts: [0; DAYS],
            weekday: ((today + 3) % 7) as usize,
        };
        let dir = exoflow_sdk::config::data_dir().join("sessions");
        if !exoflow_sdk::config::valid_storage_path(&dir) {
            return None;
        }
        for (i, entry) in std::fs::read_dir(dir).ok()?.enumerate() {
            if i >= 4096 {
                return None;
            }
            let entry = entry.ok()?;
            if entry.file_type().ok()?.is_file() {
                grid.record(today, &entry.file_name().to_string_lossy());
            }
        }
        Some(grid)
    }
    fn record(&mut self, today: u64, name: &str) {
        let Some((stamp, pid)) = name.strip_suffix(".json").and_then(|v| v.split_once('-')) else {
            return;
        };
        if pid.parse::<u32>().is_err() {
            return;
        }
        let Some(day) = stamp.parse::<u64>().ok().map(|us| us / 86_400_000_000) else {
            return;
        };
        if let Some(age) = today.checked_sub(day)
            && age < DAYS as u64
        {
            self.counts[age as usize] += 1;
        }
    }
    fn append(&self, rows: &mut Rows) {
        let w = rows.width;
        if w < 20 {
            return;
        }
        let total = self.counts.iter().copied().sum::<u16>();
        if total == 0 {
            return;
        }
        let t = rows.theme;
        let cols = WEEKS.min((w - 4) / 2);
        let count = self.counts[..cols * 7].iter().sum::<u16>();
        let title = format!("{count} new chats · {cols}w UTC");
        rows.lines.push(Line::styled(fit(&title, w), t.highlight));
        let mono = crate::ui::theme::Depth::detect() == crate::ui::theme::Depth::Mono;
        for row in 0..7 {
            let day = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"][(self.weekday + 1 + row) % 7];
            let mut line = Line::from(Span::styled(format!("{day}  "), t.muted));
            for week in (0..cols).rev() {
                let n = self.counts[week * 7 + 6 - row];
                let (shade, mark) = match n {
                    0 => (t.border, "· "),
                    1 => (t.muted, "▪ "),
                    2..=3 => (t.success, "▣ "),
                    4..=7 => (t.accent, "◆ "),
                    _ => (t.highlight, "█ "),
                };
                line.push_span(Span::styled(if mono { mark } else { "■ " }, shade));
            }
            rows.lines.push(line);
        }
        rows.lines
            .push(Line::styled(fit("Earlier      →      Today", w), t.muted));
        rows.lines.push(Line::default());
    }
}

/// Resolve settings and process files once per opening, never on animation ticks.
pub(super) struct Panel {
    provider: String,
    calendar: OnceCell<Option<Calendar>>,
    effort: String,
    memory: (String, String),
    pub(super) budget: Budget,
    top: Cell<usize>,
    max_top: Cell<usize>,
}

impl App {
    pub(super) fn open_status(&mut self, usage: bool) {
        self.status_panel = Some(Box::new(Panel {
            provider: self.provider_name(),
            calendar: OnceCell::new(),
            effort: self.effort_status(),
            memory: performance::memory_labels(),
            budget: Budget::new(&self.model, &self.settings, 0),
            top: Cell::default(),
            max_top: Cell::default(),
        }));
        self.open_picker(
            PickerKind::Status,
            "Session status",
            TABS.map(String::from).into(),
            false,
        );
        if usage && let Some(picker) = &mut self.picker {
            picker.selected = USAGE;
        }
    }

    pub(super) fn status_key(&mut self, key: KeyCode, picker: &mut Picker) -> PickerAction {
        let Some(panel) = &self.status_panel else {
            return PickerAction::Close;
        };
        let top = panel.top.get();
        let limit = panel.max_top.get();
        let tab = picker.selected;
        let offset = match key {
            KeyCode::Esc | KeyCode::Enter => {
                self.status_panel = None;
                return PickerAction::Close;
            }
            KeyCode::Right
            | KeyCode::Tab
            | KeyCode::Left
            | KeyCode::BackTab
            | KeyCode::Char('u') => {
                picker.selected = match key {
                    KeyCode::Left | KeyCode::BackTab => (tab + TABS.len() - 1) % TABS.len(),
                    KeyCode::Char('u') => {
                        if tab == USAGE {
                            0
                        } else {
                            USAGE
                        }
                    }
                    _ => (tab + 1) % TABS.len(),
                };
                panel.max_top.set(0);
                0
            }
            KeyCode::Home => 0,
            KeyCode::End => limit,
            KeyCode::Down | KeyCode::Char('j') => top + 1,
            KeyCode::Up | KeyCode::Char('k') => top.saturating_sub(1),
            KeyCode::PageDown => top + 6,
            KeyCode::PageUp => top.saturating_sub(6),
            _ => top,
        };
        panel.top.set(offset.min(limit));
        PickerAction::Keep
    }
}

struct Rows {
    theme: Theme,
    width: usize,
    lines: Vec<Line<'static>>,
}

impl Rows {
    fn column(&self) -> usize {
        match self.width {
            0..=21 => 0,
            22..=36 => 13,
            _ => 16,
        }
    }

    fn label(&self, key: &str) -> Span<'static> {
        Span::styled(format!("{key:<0$}", self.column()), self.theme.muted)
    }

    /// Wrap long paths, model names, and session IDs at whole graphemes.
    fn field(&mut self, key: &str, value: impl ToString) {
        let clean = fit(&value.to_string(), 512).replace(['\n', '\t'], " ");
        let col = self.column();
        let available = self.width - col;
        let mut label = self.label(key);
        if col == 0 {
            self.lines.push(Line::from(label));
            label = Span::raw("");
        }
        let mut value = String::new();
        let mut used = 0;
        for part in clean.graphemes(true) {
            let cells = part.width();
            if used != 0 && used + cells > available {
                self.lines.push(Line::from(vec![
                    label,
                    Span::styled(value, self.theme.text),
                ]));
                label = Span::raw(" ".repeat(col));
                value = String::new();
                used = 0;
            }
            value.push_str(part);
            used += cells;
        }
        self.lines.push(Line::from(vec![
            label,
            Span::styled(value, self.theme.text),
        ]));
    }

    fn meter(&mut self, label: &str, value: &str, percent: u16, color: Color) {
        let size = self
            .width
            .saturating_sub(self.column() + value.width() + 2)
            .min(32);
        if size < 4 || self.column() == 0 {
            self.field(label, value);
            return;
        }
        let mut line = gauge(percent, size, color, self.theme.muted);
        line.spans.insert(0, self.label(label));
        line.spans.push(Span::styled(format!("  {value}"), color));
        self.lines.push(line);
    }

    fn context(&mut self, app: &App, budget: &Budget) {
        let pct = app.context_percent;
        let color = match pct {
            95.. => self.theme.error,
            80.. => self.theme.warning,
            _ => self.theme.accent,
        };
        self.meter("Context", &format!("~{pct}%"), pct, color);
        if app.model == "deepseek-free" {
            self.field("Message", "20,000 chars · auto-compact at 85%");
        }
        self.field(
            "History",
            format!(
                "~{} / {} tokens",
                app.metrics.history_tokens, budget.history
            ),
        );
    }

    fn usage(&mut self, app: &App, panel: &Panel) {
        let u = app.usage;
        if let Some(calendar) = panel.calendar.get_or_init(Calendar::load) {
            calendar.append(self)
        }
        self.context(app, &panel.budget);
        let source = if panel.budget.source.starts_with("fallback") {
            "fallback estimate"
        } else {
            panel.budget.source
        };
        self.field("Window", format!("{} · {source}", panel.budget.window));
        self.field("Quota", "Not reported by provider");
        self.lines.push(Line::default());
        self.field("Conversation", format!("{} tokens", u.label()));
        self.field("Session", format!("{} tokens", app.session_usage.label()));
        let prefix = if u.estimated { "~" } else { "" };
        if u.total == 0 {
            self.field("Requests", "No tokens recorded yet");
        } else {
            for (name, count, color) in [
                ("Input", u.input, self.theme.accent),
                ("Output", u.output, self.theme.highlight),
            ] {
                if let Some(n) = count {
                    let percent = ((n as u128 * 100 / u.total as u128).min(100)) as u16;
                    self.meter(name, &format!("{prefix}{n}"), percent, color);
                }
            }
            if let Some(n) = u.cached {
                self.field("Cached", format!("{n} of input"));
            }
            if let Some(n) = u.reasoning {
                self.field("Reasoning", format!("{n} of output"));
            }
            if u.tool_estimate != 0 {
                self.field("Tools", format!("~{} included", u.tool_estimate));
            }
            let calls = &app.metrics.recent_tokens;
            if calls.len() > 1 {
                let peak = calls.iter().copied().max().unwrap_or_default();
                let bars: String = calls
                    .iter()
                    .map(|&n| {
                        let level = (n as u128 * 8).div_ceil(peak.max(1) as u128) as usize;
                        ['·', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][level]
                    })
                    .collect();
                self.field("Requests", bars);
                self.field(
                    "Peak",
                    format!("{prefix}{peak} tokens · last {} calls", calls.len()),
                );
            }
        }
        self.field("~ estimate", "4 bytes per token");
    }
}

impl Panel {
    pub(super) fn rows(
        &self,
        app: &App,
        tab: usize,
        width: usize,
        theme: Theme,
    ) -> Vec<Line<'static>> {
        let mut rows = Rows {
            theme,
            width,
            lines: Vec::new(),
        };
        let m = &app.metrics;
        let mode = if app.plan_mode { "Plan" } else { "Agent" };
        match tab {
            0 => {
                rows.field("Model", app.active_model_label());
                rows.field("Provider", &self.provider);
                rows.field("Connection", app.connection());
                rows.field("Mode", format!("{mode} · {}", app.access_mode().label()));
                rows.lines.push(Line::default());
                rows.context(app, &self.budget);
                rows.field("Tokens", app.usage.label());
                rows.field("Quota", "Not reported by provider");
                rows.field("Subagents", format!("{} active", m.workers()));
                rows.field(
                    "Plugins",
                    format!("{} MCP · {} skills", app.mcp_count, app.active_skill_count),
                );
                rows.field(
                    "Memory",
                    format!("{} · peak {}", self.memory.0, self.memory.1),
                );
            }
            1 => {
                rows.field("Workspace", app.cwd.display());
                rows.field("Model", app.active_model_label());
                rows.field("Provider", &self.provider);
                rows.field("Effort", &self.effort);
                if let Some(enabled) = app.thinking {
                    rows.field(
                        "Thinking",
                        if enabled {
                            "On · Agent profile"
                        } else {
                            "Off"
                        },
                    );
                }
                rows.field("Mode", mode);
                rows.field("Access", app.access_mode().label());
                rows.field("Theme", &app.theme_name);
                rows.field("Context", &app.context_level);
                rows.field(
                    "Window",
                    format!("{} · {}", self.budget.window, self.budget.source),
                );
            }
            2 => {
                rows.field(
                    "Conversation",
                    app.session_title.as_deref().unwrap_or("Untitled"),
                );
                rows.field("Session ID", &app.session_id);
                rows.field(
                    "Elapsed",
                    format!("{}s", app.session_started.elapsed().as_secs()),
                );
                rows.field("Session", format!("{} tokens", app.session_usage.label()));
                rows.field(
                    "Tools",
                    format!(
                        "{} succeeded · {} failed",
                        app.tools_succeeded, app.tools_failed
                    ),
                );
                if !app.tasks.is_empty() {
                    rows.field("Tasks", app.tasks.progress());
                }
                rows.field("Jobs", format!("{} running", app.jobs.running()));
                rows.field("Queued", app.queued.len());
                rows.field("CPU", m.cpu_label());
                rows.field("First text", m.first_text_label());
                rows.field(
                    "Rendering",
                    format!(
                        "{} µs · worst {} µs",
                        m.last.as_micros(),
                        m.worst.as_micros()
                    ),
                );
                rows.field("More", "/health · /doctor");
            }
            _ => rows.usage(app, self),
        }
        rows.lines
    }
}

pub(super) fn draw(frame: &mut Frame<'_>, area: Rect, picker: &Picker, app: &App, theme: Theme) {
    let Some(panel) = &app.status_panel else {
        return;
    };
    if area.is_empty() {
        return;
    }
    frame.render_widget(surface(theme.panel), area);
    let padding = if area.width >= 36 {
        2
    } else {
        u16::from(area.width > 2)
    };
    let width = (area.width - 2 * padding).min(88);
    let mut body = Rect::new(area.x + padding, area.y, width, area.height);
    let w = width as usize;
    let index = picker.selected;
    let names = if w >= 41 {
        TABS
    } else {
        ["Overview", "Config", "Session", "Usage"]
    };
    let mut nav = tabs(&names, index, theme.accent, theme.text);
    if nav.width() > w {
        nav = Line::from(Span::styled(
            fit(&format!("‹ {} ›", names[index]), w),
            theme.accent,
        ));
    }
    let mut head = Vec::new();
    if area.height >= 6 {
        let title = fit(&picker.title, w);
        let version = concat!("v", env!("CARGO_PKG_VERSION"));
        let mut header = Line::from(Span::styled(
            title,
            Style::default()
                .fg(theme.highlight)
                .add_modifier(Modifier::BOLD),
        ));
        if header.width() + version.width() + 2 <= w {
            header.spans.push(Span::styled(
                format!("{version:>0$}", w - header.width()),
                theme.muted,
            ));
        }
        head.push(header);
    }
    head.push(nav);
    if area.height >= 14 {
        head.push(Line::default());
    }
    let count = head.len() as u16;
    frame.render_widget(Paragraph::new(head), body);
    body.y += count;
    body.height -= count;
    if body.is_empty() {
        return;
    }
    let footer = area.height >= 4;
    body.height -= u16::from(footer);
    let lines = panel.rows(app, index, w, theme);
    let limit = lines.len().saturating_sub(body.height as usize);
    panel.max_top.set(limit);
    let top = panel.top.get().min(limit);
    panel.top.set(top);
    frame.render_widget(Paragraph::new(lines).scroll((top as u16, 0)), body);
    if footer {
        let hints = match w {
            42.. => "←→ tabs   ↑↓ scroll   u usage   Esc close",
            30.. => "←→ tabs  ↑↓ scroll  Esc",
            _ => "←→  ↑↓  Esc",
        };
        let mut bottom = Line::from(Span::styled(fit(hints, w), theme.muted));
        if limit > 0 {
            let page = format!("{} / {}", top + 1, limit + 1);
            if bottom.width() + page.width() < w {
                bottom.spans.push(Span::styled(
                    format!("{page:>0$}", w - bottom.width()),
                    theme.accent,
                ));
            }
        }
        frame.render_widget(bottom, Rect::new(body.x, body.bottom(), body.width, 1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::{ChatEvent, KeyEvent, KeyModifiers};
    use exoflow_sdk::usage::Usage;
    use ratatui::{Terminal, backend::TestBackend};
    use serde_json::json;

    fn fixture() -> App {
        let mut app = App::new(
            "Alex".into(),
            Some("deepseek-free".into()),
            None,
            false,
            false,
        );
        app.cwd = "/work/狐/🦊".into();
        app.settings["unrelated"] = json!("EXAMPLE_PRIVATE_VALUE");
        app
    }

    fn screen(app: &App, w: u16, h: u16) -> String {
        let picker = app.picker.as_ref().unwrap();
        assert_eq!(picker.kind, PickerKind::Status);
        let theme = crate::ui::theme::resolve("exocore", &app.settings);
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        let frame = terminal
            .draw(|f| draw(f, f.area(), picker, app, theme))
            .unwrap();
        assert_eq!(frame.buffer[(w - 1, h - 1)].bg, theme.panel);
        let text = frame
            .buffer
            .content
            .chunks(w as usize)
            .map(|row| {
                // TestBackend includes a blank continuation cell after wide glyphs.
                let mut line = String::new();
                let mut x = 0;
                while x < row.len() {
                    let symbol = row[x].symbol();
                    line.push_str(symbol);
                    x += symbol.width().max(1);
                }
                line
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!text.contains("EXAMPLE_PRIVATE_VALUE"));
        text
    }

    fn key(app: &mut App, code: KeyCode) {
        assert!(app.handle_key(KeyEvent::new(code, KeyModifiers::NONE)));
    }

    #[test]
    fn status_is_read_only_and_arrows_cycle_tabs() {
        let mut app = fixture();
        app.submit("/status".into());
        let overview = screen(&app, 54, HEIGHT);
        assert!(
            overview.contains("DeepSeek - Free") && overview.contains("unverified"),
            "{overview}"
        );
        key(&mut app, KeyCode::Right);
        assert!(screen(&app, 54, HEIGHT).contains("/work/狐/🦊"));
        key(&mut app, KeyCode::Tab);
        assert!(screen(&app, 54, HEIGHT).contains(&app.session_id));
        key(&mut app, KeyCode::Char('u'));
        assert!(screen(&app, 54, HEIGHT).contains("No tokens recorded"));
        key(&mut app, KeyCode::Right);
        assert_eq!(app.picker.as_ref().unwrap().selected, 0);
        key(&mut app, KeyCode::Left);
        assert_eq!(app.picker.as_ref().unwrap().selected, USAGE);
        key(&mut app, KeyCode::Esc);
        assert!(app.status_panel.is_none() && app.picker.is_none());
        assert!(app.messages.is_empty() && app.history.is_empty());
    }

    #[test]
    fn usage_uses_measured_totals_and_bounded_activity() {
        let mut app = fixture();
        for n in 1..=30 {
            app.handle_chat_event(ChatEvent::Usage(Usage {
                total: n * 4,
                input: Some(n * 3),
                output: Some(n),
                cached: Some(n),
                tool_estimate: n,
                ..Default::default()
            }));
        }
        assert_eq!(app.metrics.recent_tokens.len(), 24);
        app.submit("/usage".into());
        let usage = screen(&app, 54, HEIGHT + 5);
        for needle in [
            "1860 tokens",
            "1395",
            "465",
            "~465 included",
            "120 tokens · last 24 calls",
            "━",
            "█",
            "Not reported",
        ] {
            assert!(usage.contains(needle), "{needle} absent from {usage}");
        }
        assert!(!usage.contains("Reasoning"));
        app.is_loading = true;
        app.cancellation = Some(tokio_util::sync::CancellationToken::new());
        app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(!app.cancellation.unwrap().is_cancelled());
        assert!(app.picker.is_none() && !app.should_quit);
    }

    #[test]
    fn narrow_status_wraps_graphemes_and_clamps_scroll_after_resize() {
        let mut app = fixture();
        app.submit("/usage".into());
        for (w, h) in [(1, 1), (15, 4), (30, 6), (38, 9)] {
            screen(&app, w, h);
        }
        key(&mut app, KeyCode::End);
        assert!(screen(&app, 38, 9).contains("4 bytes per token"));
        screen(&app, 80, HEIGHT);
        assert_eq!(app.status_panel.as_ref().unwrap().top.get(), 0);
        key(&mut app, KeyCode::Char('u'));
        key(&mut app, KeyCode::Right);
        app.cwd = "/work/狐/🦊/cafe\u{301}/\x1b[31mtest".into();
        let config = screen(&app, 38, HEIGHT);
        assert!(config.contains("狐/🦊/cafe\u{301}"));
        assert!(!config.contains("\x1b"));
    }

    #[test]
    fn activity_counts_only_native_session_ids_within_the_window() {
        let mut grid = Calendar {
            counts: [0; DAYS],
            weekday: 0,
        };
        for age in [0, 1, 1, 83, 84, -1] {
            let stamp = (20110i64 - age) * 86_400_000_000;
            grid.record(20110, &format!("{stamp}-123.json"));
            grid.record(20110, &format!("{stamp}-123.bak"));
        }
        assert_eq!(grid.counts[0], 1);
        assert_eq!(grid.counts[1], 2);
        assert_eq!(grid.counts[83], 1);
        assert_eq!(grid.counts.iter().sum::<u16>(), 4);
    }
}
