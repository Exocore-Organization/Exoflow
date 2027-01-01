use std::{
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, OnceLock, RwLock},
};

use serde_json::Value;
use tokio::{
    sync::{Mutex, mpsc},
    time::Duration,
};
use tokio_util::sync::CancellationToken;
use unicode_width::UnicodeWidthStr;

use crate::error::Result;

/// Column count used when the terminal cannot be detected (or is not a TTY).
const DEFAULT_PANEL_WIDTH: usize = 88;
const MIN_PANEL_WIDTH: usize = 24;
const MAX_PANEL_WIDTH: usize = 120;
/// `(Ctrl+O)` plus the single space on each side.
const PANEL_HINT: &str = " (Ctrl+O) ";

#[derive(Clone, Default)]
pub struct ToolContext {
    pub cwd: Option<PathBuf>,
    pub allow_shell: bool,
    pub allow_file_writes: bool,
    pub allow_memory_writes: bool,
    pub allow_mcp_calls: bool,
    pub cancellation: CancellationToken,
    pub timeout: Option<Duration>,
    pub max_output_bytes: Option<usize>,
    pub shell_input: Option<Arc<Mutex<mpsc::Receiver<String>>>>,
    pub shell_output: Option<mpsc::Sender<String>>,
    pub shell_pid: Option<Arc<std::sync::atomic::AtomicU32>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

impl ToolDefinition {
    pub fn to_api_format(&self) -> Value {
        serde_json::json!({
            "type": "function",
            "function": {
                "name": super::wire_name(&self.name),
                "description": self.description,
                "parameters": self.input_schema,
            }
        })
    }
}

pub trait Tool: Send + Sync {
    fn definition(&self) -> ToolDefinition;
    fn report<'a>(
        &'a self,
        input: Value,
        ctx: Option<&'a mut ToolContext>,
    ) -> Pin<Box<dyn Future<Output = Result<super::ToolReport>> + Send + 'a>> {
        Box::pin(async move {
            self.execute(input, ctx)
                .await
                .map(super::ToolReport::completed)
        })
    }
    fn execute<'a>(
        &'a self,
        input: Value,
        context: Option<&'a mut ToolContext>,
    ) -> Pin<Box<dyn Future<Output = Result<String>> + Send + 'a>>;
}

/// Strip terminal control bytes while keeping printable Unicode intact.
pub(crate) fn sanitize_text(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\n' => output.push('\n'),
            '\t' => output.push_str("    "),
            '\r' => {}
            ch if ch.is_control() => {}
            ch => output.push(ch),
        }
    }
    output
}

/// Resolve the usable card width from the terminal environment.
///
/// The TUI re-renders cards against its own frame width, so this value only
/// matters for direct SDK consumers. `$COLUMNS` is the portable source; we fall
/// back to a sensible 88-column default when it is missing or implausible.
fn terminal_width() -> usize {
    std::env::var("COLUMNS")
        .ok()
        .and_then(|value| value.trim().parse::<usize>().ok())
        .or_else(|| {
            std::env::var("TERM_COLUMNS")
                .ok()
                .and_then(|value| value.trim().parse::<usize>().ok())
        })
        .filter(|width| *width >= MIN_PANEL_WIDTH)
        .unwrap_or(DEFAULT_PANEL_WIDTH)
        .clamp(MIN_PANEL_WIDTH, MAX_PANEL_WIDTH)
}

/// Short path relative to the working directory, falling back to the file name.
pub(crate) fn short_path(path: &Path) -> String {
    if let Ok(cwd) = std::env::current_dir()
        && let Ok(relative) = path.strip_prefix(&cwd)
        && !relative.as_os_str().is_empty()
    {
        return relative.display().to_string();
    }
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Derive the lowercase tool tag used in the summary row (`[read]`, `[tree]`...).
fn tool_tag(title: &str) -> String {
    title
        .split([':', ' '])
        .next()
        .unwrap_or(title)
        .to_ascii_lowercase()
}

fn truncate_to_width(text: &str, width: usize) -> String {
    if UnicodeWidthStr::width(text) <= width {
        return text.to_owned();
    }
    let mut output = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let ch_width = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + ch_width > width.saturating_sub(1) {
            break;
        }
        output.push(ch);
        used += ch_width;
    }
    output.push('…');
    output
}

/// Hard-wrap a single body line so the right border never drifts.
fn wrap_body_line(line: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    if line.is_empty() {
        return vec![String::new()];
    }
    let mut rows = Vec::new();
    let mut current = String::new();
    let mut used = 0usize;
    for ch in line.chars() {
        let ch_width = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + ch_width > width && !current.is_empty() {
            rows.push(std::mem::take(&mut current));
            used = 0;
        }
        current.push(ch);
        used += ch_width;
    }
    rows.push(current);
    rows
}

fn top_border(title: &str, total: usize) -> String {
    let prefix = "┌─ ";
    let suffix = "─┐";
    let fixed = UnicodeWidthStr::width(prefix)
        + UnicodeWidthStr::width(PANEL_HINT)
        + UnicodeWidthStr::width(suffix)
        + 1; // one space between the title and the first rail
    // Reserve at least one rail dash after the title.
    let available = total.saturating_sub(fixed + 1).max(1);
    let title = truncate_to_width(title, available);
    let used = UnicodeWidthStr::width(prefix)
        + UnicodeWidthStr::width(title.as_str())
        + 1
        + UnicodeWidthStr::width(PANEL_HINT)
        + UnicodeWidthStr::width(suffix);
    let fill = total.saturating_sub(used).max(1);
    format!("{prefix}{title} {}{PANEL_HINT}{suffix}", "─".repeat(fill))
}

fn content_row(text: &str, inner: usize) -> String {
    let text = truncate_to_width(text, inner);
    format!(
        "│ {}{} │",
        text,
        " ".repeat(inner.saturating_sub(UnicodeWidthStr::width(text.as_str())))
    )
}

/// Format a tool result as a solid single-line box card.
///
/// Layout:
///
/// ```text
/// ┌─ Read: src/main.rs ────────────────────────── (Ctrl+O) ─┐
/// │ [read] file: src/main.rs | lines 1-32 of 64             │
/// │                                                         │
/// │     1 │ fn main() {                                     │
/// └─────────────────────────────────────────────────────────┘
/// ```
pub fn format_panel(title: &str, summary: &str, body: &str) -> String {
    format_panel_sized(title, summary, body, terminal_width())
}

/// Width-aware variant used by tests and by callers that already know the frame size.
pub(crate) fn format_panel_sized(title: &str, summary: &str, body: &str, width: usize) -> String {
    let title = sanitize_text(title);
    let summary = sanitize_text(summary);
    let body = sanitize_text(body);
    let total = width.clamp(MIN_PANEL_WIDTH, MAX_PANEL_WIDTH);
    let inner = total.saturating_sub(4).max(1);
    let tag = tool_tag(&title);

    let mut rows = Vec::new();
    rows.push(top_border(&title, total));
    rows.push(content_row(&format!("[{tag}] {summary}"), inner));
    rows.push(content_row("", inner));
    let mut wrote_body = false;
    for line in body.lines() {
        for part in wrap_body_line(line, inner) {
            rows.push(content_row(&part, inner));
            wrote_body = true;
        }
    }
    if !wrote_body {
        rows.push(content_row("(no output)", inner));
    }
    rows.push(format!("└{}┘", "─".repeat(total.saturating_sub(2))));
    rows.join("\n")
}

type Registry = RwLock<Vec<Arc<dyn Tool>>>;

fn registry() -> &'static Registry {
    static TOOLS: OnceLock<Registry> = OnceLock::new();
    TOOLS.get_or_init(|| RwLock::new(crate::tools::builtin_tools()))
}

/// Register a tool. Re-registering a name replaces its implementation in place.
pub fn register_tool(tool: Arc<dyn Tool>) {
    let name = tool.definition().name;
    let mut tools = registry().write().expect("tool registry poisoned");
    if let Some(current) = tools
        .iter_mut()
        .find(|current| current.definition().name == name)
    {
        *current = tool;
    } else {
        tools.push(tool);
    }
}

pub fn get_registered_tools() -> Vec<Arc<dyn Tool>> {
    registry().read().expect("tool registry poisoned").clone()
}

pub fn get_tool(name: &str) -> Option<Arc<dyn Tool>> {
    let name = super::local_name(name);
    registry()
        .read()
        .expect("tool registry poisoned")
        .iter()
        .find(|tool| tool.definition().name == name)
        .cloned()
}

#[cfg(test)]
mod formatting_tests {
    use super::{format_panel_sized, sanitize_text};
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn panels_use_solid_single_line_borders_and_stay_aligned() {
        let content = format_panel_sized(
            "Read: src/main.rs",
            "file: src/main.rs | lines 1-2 of 2",
            "    1 | fn main() {}\n    2 | let name = '\u{4E16}\u{754C}';",
            72,
        );
        assert!(content.starts_with("┌─ Read: src/main.rs "));
        assert!(content.contains(" (Ctrl+O) ─┐"));
        assert!(content.contains("│ [read] file: src/main.rs"));
        assert!(content.contains('\u{4E16}'));
        assert!(content.ends_with('┘'));
        assert!(!content.contains("+---"));
        let widths = content
            .lines()
            .map(UnicodeWidthStr::width)
            .collect::<Vec<_>>();
        assert!(
            widths.iter().all(|width| *width == 72),
            "all rows must be exactly 72 columns wide: {widths:?}"
        );
    }

    #[test]
    fn panels_wrap_long_lines_without_overflow() {
        let long = "x".repeat(400);
        let title = "Read: ".to_owned() + &"very/".repeat(40) + "file.rs";
        let content = format_panel_sized(&title, "root: /tmp", &long, 60);
        assert!(
            content.lines().all(|row| UnicodeWidthStr::width(row) == 60),
            "wrapped rows must keep the right border aligned"
        );
        assert!(content.lines().count() > 4);
    }

    #[test]
    fn sanitize_text_strips_terminal_control_but_keeps_unicode() {
        assert_eq!(
            sanitize_text("ok\u{1b}[31m \u{4E16}\u{754C}"),
            "ok[31m \u{4E16}\u{754C}"
        );
        assert_eq!(sanitize_text("a\tb"), "a    b");
    }
}
