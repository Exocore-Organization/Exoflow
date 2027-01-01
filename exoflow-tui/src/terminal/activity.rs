//! Presentation state only. A single top-level transcript message owns a
//! group. Child messages keep their own identity, revision and expanded bit.
use super::*;
use exoflow_sdk::tools::local_name;
use ratatui::layout::Rect;
use render::details::sanitize;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Item {
    pub group: u64,
    pub child: Option<usize>,
}

impl Item {
    pub fn parent(group: u64) -> Self {
        Self { group, child: None }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Action {
    Read,
    Created,
    Wrote,
    Edited,
    Ran,
    Explored,
    Searched,
    Fetched,
    Patched,
    Other,
}

impl Action {
    fn from_name(name: &str) -> Self {
        match local_name(name) {
            "read" | "read_file" => Self::Read,
            "write" | "write_file" => Self::Wrote,
            "create" => Self::Created,
            "edit" => Self::Edited,
            "apply_patch" | "patch" => Self::Patched,
            "shell" | "bash" | "terminal" => Self::Ran,
            "tree" | "list" | "read_folder-exocore" => Self::Explored,
            "glob" | "grep" | "search" | "wikipedia" => Self::Searched,
            "fetch" | "fetch_site" => Self::Fetched,
            _ => Self::Other,
        }
    }

    fn verb(self, running: bool) -> &'static str {
        let (done, active) = match self {
            Self::Read => ("Read", "Reading"),
            Self::Created => ("Created", "Creating"),
            Self::Wrote => ("Wrote", "Writing"),
            Self::Edited => ("Edited", "Editing"),
            Self::Ran => ("Ran", "Running"),
            Self::Explored => ("Explored", "Exploring"),
            Self::Searched => ("Searched", "Searching"),
            Self::Fetched => ("Fetched", "Fetching"),
            Self::Patched => ("Applied patch", "Applying patch"),
            Self::Other => ("Used", "Using"),
        };
        if running { active } else { done }
    }

    fn quantity(self, n: usize) -> String {
        match self {
            Self::Ran => format!("Ran {n} commands"),
            Self::Searched => format!("Searched {n} times"),
            Self::Explored => format!("Explored {n} directories"),
            Self::Fetched => format!("Fetched {n} pages"),
            Self::Other | Self::Patched => format!("{n} tool calls"),
            _ => format!("{} {n} files", self.verb(false)),
        }
    }
}

pub(super) struct Call {
    pub message: DisplayMessage,
    action: Action,
    target: String,
    pub running: bool,
    problem: String,
    duration: Option<String>,
}

fn brief(value: &str) -> String {
    crate::ui::r#box::fit(&sanitize(value), 512)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// Keep the executable visible when a command begins with an environment
// assignment. The original, redacted command is still in the detail rows.
fn command_label(command: &str) -> String {
    let mut label = command;
    while let Some((word, rest)) = label.split_once(' ') {
        let Some((name, value)) = word.split_once('=') else {
            break;
        };
        if name.is_empty()
            || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            || value.contains(['\'', '"', '\\'])
        {
            break;
        }
        label = rest.trim_start();
    }
    let mut words = label.split_whitespace();
    let executable = words.next().unwrap_or_default();
    if matches!(
        executable,
        "cargo" | "git" | "npm" | "pnpm" | "yarn" | "go" | "docker"
    ) && let Some(sub) = words.next()
        && !sub.starts_with('-')
    {
        return format!("{executable} {sub}");
    }
    label.to_owned()
}

fn diagnostic(text: &str) -> String {
    let first = text.lines().next().unwrap_or("");
    if let Some(code) = first
        .split(" · ")
        .find_map(|s| s.strip_prefix("exit ")?.parse::<i32>().ok())
    {
        return format!("Exit code {code}");
    }
    let sample = text.chars().take(512).collect::<String>().to_lowercase();
    for (pattern, label) in [
        ("not found", "File not found"),
        ("no such file", "File not found"),
        ("denied", "Permission denied"),
        ("cancel", "Cancelled"),
        ("timed out", "Timed out"),
        ("timeout", "Timed out"),
        ("blocked", "Blocked"),
        ("rejected", "Rejected"),
    ] {
        if sample.contains(pattern) {
            return label.into();
        }
    }
    "Failed".into()
}

fn worker_label(name: &str) -> (&str, &str) {
    name.split_once(": ")
        .filter(|(s, _)| s.starts_with("Worker "))
        .unwrap_or(("", name))
}

impl Call {
    fn new(message: DisplayMessage, cwd: &Path, running: bool) -> Self {
        let (_, name) = worker_label(&message.label);
        let action = Action::from_name(name);
        let path = message.tool_path.as_deref().map(|p| {
            let path = Path::new(p);
            if path == cwd {
                ".".to_owned()
            } else {
                path.strip_prefix(cwd)
                    .unwrap_or(path)
                    .to_string_lossy()
                    .into_owned()
            }
        });
        let target = match action {
            Action::Explored if path.as_deref() == Some(".") => "workspace".to_owned(),
            Action::Other => match local_name(name) {
                "ask_question" => "Question".to_owned(),
                "goal_progress" => "Goal progress".to_owned(),
                "subagents" => "Subagents".to_owned(),
                "memory" => "Memory".to_owned(),
                "cshell" => format!(
                    "Background · {}",
                    brief(message.tool_command.as_deref().unwrap_or("jobs"))
                ),
                value => brief(value).replace('_', " "),
            },
            Action::Ran | Action::Searched | Action::Fetched => brief(
                message
                    .tool_command
                    .as_deref()
                    .or(path.as_deref())
                    .unwrap_or(""),
            ),
            _ => brief(path.as_deref().unwrap_or("")),
        };
        let target = if action == Action::Ran {
            command_label(&target)
        } else {
            target
        };
        let mut call = Self {
            message,
            action,
            target,
            running,
            problem: String::new(),
            duration: None,
        };
        if !running {
            call.finish();
        }
        call
    }

    fn finish(&mut self) {
        self.running = false;
        let text = self.message.text.as_str();
        let mut end = text.len().min(2048);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let text = &text[..end];
        if self.message.role == MessageRole::Error {
            self.problem = diagnostic(text);
        }
        self.duration = text
            .lines()
            .next()
            .and_then(|s| {
                s.split(" · ").find(|s| {
                    s.strip_suffix(" ms")
                        .is_some_and(|n| n.parse::<u64>().is_ok())
                })
            })
            .map(str::to_string);
    }

    pub fn title(&self, prefs: Prefs, width: usize) -> String {
        let verb = if prefs.raw {
            worker_label(&self.message.label).1
        } else if self.action == Action::Other {
            ""
        } else {
            self.action.verb(self.running)
        };
        let target = if self.action == Action::Ran && !prefs.preview {
            "command"
        } else {
            &self.target
        };
        let suffix = if !self.problem.is_empty() {
            if prefs.compact_errors {
                format!(" · {}", self.problem)
            } else {
                " · Failed".into()
            }
        } else if prefs.duration
            && let Some(ms) = &self.duration
        {
            format!(" · {ms}")
        } else {
            String::new()
        };
        let budget = width.saturating_sub(suffix.width());
        let mut body = format!("{verb} {target}").trim().to_owned();
        if body.width() > budget
            && let Some((_, file)) = target.rsplit_once(['/', '\\'])
            && matches!(
                self.action,
                Action::Read | Action::Wrote | Action::Created | Action::Edited | Action::Explored
            )
        {
            body = format!("{verb} …/{file}");
        }
        if !self.problem.is_empty() && budget < 5 {
            return format!("! {}", self.problem);
        }
        format!("{}{suffix}", crate::ui::r#box::fit(&body, budget))
    }
}

pub(super) struct Group {
    pub open: bool,
    pub calls: Vec<Call>,
    pub running: BTreeSet<usize>,
    pub failed: usize,
    same: bool,
    owner: String,
}

impl Group {
    pub fn title(&self, prefs: Prefs, width: usize) -> String {
        let count = self.calls.len();
        let last = self.running.last().copied().unwrap_or(count - 1);
        let owner = if self.owner.is_empty() {
            String::new()
        } else {
            format!("{} · ", self.owner)
        };
        let room = width.saturating_sub(owner.width());
        if self.failed > 0
            && count > 1
            && room < format!("{count} tool calls · {} failed", self.failed).width()
        {
            let short = format!("{count} calls · {} failed", self.failed);
            return if owner.width() + short.width() <= width {
                format!("{owner}{short}")
            } else {
                format!("{short} · {}", self.owner)
            };
        }
        let title = if count == 1 && self.open && self.failed == 0 && self.running.is_empty() {
            "1 tool call".to_owned()
        } else if count == 1 {
            self.calls[0].title(prefs, room)
        } else if self.failed > 0 {
            format!("{count} tool calls · {} failed", self.failed)
        } else if self.same && self.running.is_empty() && !prefs.raw {
            self.calls[0].action.quantity(count)
        } else {
            let prefix = if room < 32 {
                format!("{count} calls")
            } else {
                format!("{count} tool calls")
            };
            if room < prefix.width() + 7 {
                prefix
            } else {
                let tail = self.calls[last].title(prefs, room.saturating_sub(prefix.width() + 3));
                format!("{prefix} · {tail}")
            }
        };
        format!("{owner}{title}")
    }
}

// Settings validation, toggling and rendering share one table of defaults.
macro_rules! preferences {
    ($($field:ident = $section:ident.$key:ident($default:literal)),+ $(,)?) => {
        #[derive(Clone,Copy,Debug,PartialEq,Eq)]
        pub(super) struct Prefs { $(pub $field: bool),+ }
        const SETTINGS: &[(&str,&str,bool)] = &[
            $((stringify!($section),stringify!($key),$default)),+
        ];
        impl Prefs {
            pub fn read(settings:&Value) -> Self {
                let ui=&settings["ui"];
                let mut prefs=Self {
                    $($field: ui[stringify!($section)][stringify!($key)].as_bool().unwrap_or($default)),+
                };
                prefs.ascii |= std::env::var("TERM").is_ok_and(|s| s=="dumb");
                prefs
            }
        }
    };
}
preferences! {
    group = tools.group_consecutive(true),
    collapsed = tools.collapsed_by_default(true),
    duration = tools.show_duration(false),
    raw = tools.show_raw_tool_names(false),
    preview = tools.show_command_preview(true),
    syntax = tools.syntax_highlighting(true),
    remember = tools.remember_expansion(true),
    mouse = tools.mouse_interaction(true),
    compact_errors = tools.compact_errors(true),
    ascii = tools.ascii(false),
    compact = conversation.compact_mode(true),
    minimal = conversation.minimal_indentation(true),
    smooth = conversation.smooth_streaming(true),
}

#[derive(Default)]
pub(super) struct History {
    pub groups: HashMap<u64, Group>,
    ids: HashMap<u64, (u64, usize)>,
    pub focus: Option<Item>,
    pub hover: Option<Item>,
    pub press: Option<(Item, u16, u16)>,
    pub visible: Vec<Option<Item>>,
    pub positions: Vec<(usize, Item)>,
    pub anchor: Option<(u64, usize, usize)>,
    pub reveal: Option<Item>,
    pub revision: u64,
}

impl History {
    pub fn dirty(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.visible.clear();
    }
    pub fn reset_pointer(&mut self) {
        self.visible.clear();
        self.hover = None;
        self.press = None;
    }
    pub fn hit(&self, area: Rect, x: u16, y: u16) -> Option<Item> {
        if !rect_contains(area, x, y) {
            return None;
        }
        self.visible.get(usize::from(y - area.y)).copied().flatten()
    }
    pub fn stop_running(&mut self) {
        for group in self.groups.values_mut() {
            for index in std::mem::take(&mut group.running) {
                let call = &mut group.calls[index];
                call.message.role = MessageRole::Error;
                call.message
                    .text
                    .push_str("\nInterrupted before completion.");
                call.message.revision += 1;
                call.finish();
                group.failed += 1;
            }
        }
        self.dirty();
    }
}

impl App {
    pub(super) fn add_call(&mut self, id: u64, mut message: DisplayMessage, running: bool) {
        if self.activity.ids.contains_key(&id) {
            return;
        }
        let prefs = Prefs::read(&self.settings);
        let owner = worker_label(&message.label).0.to_string();
        let prior = self.messages.last().map(|m| m.id).filter(|id| {
            prefs.group
                && self
                    .activity
                    .groups
                    .get(id)
                    .is_some_and(|g| g.owner == owner)
        });
        let gid = prior.unwrap_or_else(|| {
            let gid = self.push_message(DisplayMessage::new(
                MessageRole::Tool,
                String::new(),
                String::new(),
            ));
            self.activity.groups.insert(
                gid,
                Group {
                    open: !prefs.collapsed,
                    calls: Vec::new(),
                    running: BTreeSet::new(),
                    failed: 0,
                    same: true,
                    owner,
                },
            );
            gid
        });
        message.id = self.alloc_message_id();
        let group = self.activity.groups.get_mut(&gid).unwrap();
        let index = group.calls.len();
        let call = Call::new(message, &self.cwd, running);
        if running {
            group.running.insert(index);
        }
        if call.message.role == MessageRole::Error {
            group.failed += 1;
        }
        if let Some(first) = group.calls.first() {
            group.same &= first.action == call.action;
        }
        group.calls.push(call);
        self.activity.ids.insert(id, (gid, index));
        self.activity.dirty();
    }

    pub(super) fn finish_call(&mut self, id: u64, name: String, content: String, failed: bool) {
        let role = if failed {
            MessageRole::Error
        } else {
            MessageRole::Tool
        };
        if let Some(&(group, index)) = self.activity.ids.get(&id) {
            let group = self.activity.groups.get_mut(&group).unwrap();
            if !group.running.remove(&index) {
                return;
            }
            let call = &mut group.calls[index];
            call.message.role = role;
            call.message.text = content;
            call.message.revision += 1;
            call.finish();
            if failed {
                group.failed += 1;
            }
            self.activity.dirty();
        } else {
            self.add_call(id, DisplayMessage::new(role, name, content), false);
        }
        if failed {
            self.tools_failed += 1;
        } else {
            self.tools_succeeded += 1;
        }
    }

    pub(super) fn append_shell_output(&mut self, id: u64, output: &str) {
        if let Some(&(gid, index)) = self.activity.ids.get(&id) {
            let group = self.activity.groups.get_mut(&gid).unwrap();
            let call = &mut group.calls[index];
            if call.running {
                let text = &mut call.message.text;
                text.push_str(output);
                if text.len() > 64 * 1024 {
                    let mut start = text.len() - 48 * 1024;
                    while !text.is_char_boundary(start) {
                        start += 1;
                    }
                    text.drain(..start);
                }
                call.message.revision += 1;
                if call.message.expanded && group.open {
                    self.activity.dirty();
                }
            }
        }
    }

    // Historical tool requests are inert data. Pair by provider call ID and
    // start order, not by operation name or tool result arrival order.
    pub(super) fn restore_transcript(&mut self, mut report: Option<context::Report>) {
        self.activity = History::default();
        let mut pending = HashMap::new();
        let history = std::mem::take(&mut self.history);
        for (index, m) in history.iter().enumerate() {
            if let Some(display) = display_history_message(m) {
                let id = self.push_message(display);
                // A summary already occupies the first assistant row in saved history.
                if index == 0
                    && let Some(r) = report.take_if(|r| !r.local)
                    && let Some(summary) = r.with_summary(m)
                {
                    self.compactions.insert(id, summary);
                }
            }
            if let Some(mut r) = report.take_if(|r| r.local && r.position == index + 1) {
                r.notes = format!("Shortened {}.", r.description()).into();
                self.push_compaction(r);
            }
            if m["role"] == "assistant" {
                for call in m["tool_calls"].as_array().into_iter().flatten() {
                    let f = &call["function"];
                    let name = f["name"].as_str().unwrap_or("tool");
                    let input = &f["arguments"];
                    let parsed = input
                        .as_str()
                        .and_then(|s| serde_json::from_str::<Value>(s).ok());
                    let (command, path) =
                        events::tool_target(name, parsed.as_ref().unwrap_or(input));
                    let id = events::tool_id();
                    pending.insert(call["id"].as_str().unwrap_or_default(), id);
                    self.add_call(
                        id,
                        DisplayMessage {
                            tool_path: path,
                            tool_command: command,
                            ..DisplayMessage::new(MessageRole::Tool, name.into(), String::new())
                        },
                        true,
                    );
                }
            } else if m["role"] == "tool" {
                let id = pending
                    .remove(m["tool_call_id"].as_str().unwrap_or_default())
                    .unwrap_or_else(events::tool_id);
                let text = m["content"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| m["content"].to_string());
                let failed = m["is_error"] == true
                    || [
                        "Failed",
                        "Error",
                        "Cancelled",
                        "TimedOut",
                        "Skipped",
                        "Rejected",
                        "Permission denied",
                        "Repeated identical",
                    ]
                    .iter()
                    .any(|s| text.starts_with(s));
                let (succeeded, errors) = (self.tools_succeeded, self.tools_failed);
                self.finish_call(id, "tool".into(), text, failed);
                (self.tools_succeeded, self.tools_failed) = (succeeded, errors);
            }
        }
        self.history = history;
        self.activity.stop_running();
    }
}

impl App {
    pub(super) fn tool_setting(&mut self, name: &str, value: Option<&str>) -> bool {
        let Some((group, short)) = name.split_once('.') else {
            return false;
        };
        let Some((_, _, default)) = SETTINGS
            .iter()
            .find(|(section, key, _)| *section == group && *key == short)
        else {
            return false;
        };
        let mut ui = self.settings["ui"].clone();
        if !ui.is_object() {
            ui = json!({});
        }
        if !ui[group].is_object() {
            ui[group] = json!({});
        }
        let next = match value {
            None => !ui[group][short].as_bool().unwrap_or(*default),
            Some("on" | "true" | "1") => true,
            Some("off" | "false" | "0") => false,
            _ => {
                self.push_error(format!("Use /settings {name} on or off."));
                return true;
            }
        };
        ui[group][short] = json!(next);
        self.set_setting("ui", ui);
        self.activity.reset_pointer();
        self.activity.dirty();
        self.render_cache.clear_messages();
        self.push_info(format!("{name} · {}", if next { "on" } else { "off" }));
        true
    }

    pub(super) fn capture_mouse(&self) -> bool {
        !self.native_selection
            && self.settings["ui"]["tools"]["mouse_interaction"]
                .as_bool()
                .unwrap_or(true)
    }

    fn set_open(&mut self, item: Item, desired: Option<bool>) {
        let keep = Prefs::read(&self.settings).remember;
        let Some(group) = self.activity.groups.get_mut(&item.group) else {
            return;
        };
        let open = match item.child {
            Some(i) => {
                let Some(call) = group.calls.get_mut(i) else {
                    return;
                };
                let state = &mut call.message.expanded;
                *state = desired.unwrap_or(!*state);
                *state
            }
            None => {
                group.open = desired.unwrap_or(!group.open);
                if !group.open && !keep {
                    for c in &mut group.calls {
                        c.message.expanded = false;
                    }
                }
                group.open
            }
        };
        let index = self
            .activity
            .positions
            .iter()
            .find(|(_, pos)| *pos == item)
            .map(|(line, _)| *line);
        if let Some(index) = index {
            let top = self
                .last_transcript_max_scroll
                .saturating_sub(self.transcript_scroll);
            let mut offset = index.saturating_sub(top);
            if open {
                offset = offset.min(self.last_transcript_area.height as usize / 3);
            }
            let id = item.child.map_or(item.group, |i| group.calls[i].message.id);
            self.activity.anchor = Some((id, 0, offset));
        }
        self.activity.hover = None;
        self.activity.dirty();
    }

    pub(super) fn tool_key(&mut self, key: KeyEvent) -> bool {
        let code = key.code;
        let toggle =
            key.modifiers == KeyModifiers::CONTROL && matches!(code, KeyCode::Char('o' | 'O'));
        if self.shell_focus || self.activity.groups.is_empty() {
            return false;
        }
        let focus = self.activity.focus;
        // Preserve the existing output-card shortcut when a standalone
        // code, diff or error card follows the latest tool group.
        if toggle
            && focus.is_none()
            && self
                .messages
                .iter()
                .rev()
                .find(|m| matches!(m.role, MessageRole::Tool | MessageRole::Error))
                .is_some_and(|m| !self.activity.groups.contains_key(&m.id))
        {
            return false;
        }
        if toggle || code == KeyCode::F(6) {
            if focus.is_some() && !toggle {
                self.activity.focus = None;
                return true;
            }
            let item = focus
                .or_else(|| {
                    self.activity
                        .visible
                        .iter()
                        .rev()
                        .flatten()
                        .copied()
                        .find(|i| i.child.is_none())
                })
                .or_else(|| {
                    self.messages
                        .iter()
                        .rev()
                        .find(|m| self.activity.groups.contains_key(&m.id))
                        .map(|m| Item::parent(m.id))
                });
            if let Some(item) = item {
                self.activity.focus = Some(item);
                self.activity.reveal = Some(item);
                if toggle {
                    self.set_open(item, None);
                }
                return true;
            }
        }
        if code == KeyCode::End
            && key.modifiers.is_empty()
            && (focus.is_some() || self.input.is_empty())
        {
            self.activity.focus = None;
            self.activity.anchor = None;
            self.activity.reveal = None;
            self.transcript_scroll = 0;
            self.activity.reset_pointer();
            return true;
        }
        let Some(item) = focus else { return false };
        match code {
            KeyCode::Esc => self.activity.focus = None,
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Down | KeyCode::Up => {
                let back = matches!(code, KeyCode::BackTab | KeyCode::Up)
                    || key.modifiers.contains(KeyModifiers::SHIFT);
                let mut next = None;
                // Traverse the group and child states, even when several
                // key events arrive before the next frame.
                if let Some(group) = self.activity.groups.get(&item.group) {
                    if back {
                        if let Some(i) = item.child {
                            next = Some(Item {
                                group: item.group,
                                child: i.checked_sub(1),
                            });
                        }
                    } else if group.open {
                        let i = item.child.map_or(0, |i| i + 1);
                        if i < group.calls.len() {
                            next = Some(Item {
                                group: item.group,
                                child: Some(i),
                            });
                        }
                    }
                }
                if next.is_none() {
                    let ids = self
                        .messages
                        .iter()
                        .map(|m| m.id)
                        .filter(|id| self.activity.groups.contains_key(id))
                        .collect::<Vec<_>>();
                    if let Some(idx) = ids.iter().position(|id| *id == item.group) {
                        let index = if back {
                            idx.checked_sub(1)
                        } else {
                            (idx + 1 < ids.len()).then_some(idx + 1)
                        };
                        if let Some(i) = index {
                            let group = &self.activity.groups[&ids[i]];
                            next = Some(Item {
                                group: ids[i],
                                child: (back && group.open).then(|| group.calls.len() - 1),
                            });
                        }
                    }
                }
                if let Some(target) = next {
                    self.activity.focus = Some(target);
                    self.activity.reveal = Some(target);
                }
            }
            KeyCode::Enter => self.set_open(item, None),
            KeyCode::Right => self.set_open(item, Some(true)),
            KeyCode::Left => {
                if let Some(i) = item.child
                    && !self.activity.groups[&item.group].calls[i].message.expanded
                {
                    let parent = Item::parent(item.group);
                    self.activity.focus = Some(parent);
                    self.activity.reveal = Some(parent);
                } else {
                    self.set_open(item, Some(false));
                }
            }
            KeyCode::PageUp | KeyCode::PageDown => return false,
            _ => {
                self.activity.focus = None;
                return false;
            }
        }
        true
    }

    pub(super) fn tool_release(&mut self, x: u16, y: u16) -> bool {
        let Some((item, px, py)) = self.activity.press.take() else {
            return false;
        };
        if (x, y) != (px, py)
            || self.activity.hit(self.last_transcript_area, x, y) != Some(item)
            || self.has_selection()
            || self.picker.is_some()
            || self.pending_permission.is_some()
        {
            return false;
        }
        self.transcript_drag_anchor = None;
        self.activity.focus = None;
        self.set_open(item, None);
        true
    }
}
