//! Inline completion reads the installed inventory once per mention.
//! Resolving, connecting and executing tools stay on the submit path.
use super::{App, KeyCode, KeyEvent, MAX_INPUT_BYTES, logger, plugins};
use std::collections::BTreeMap;

pub(super) struct Entry {
    pub name: String,
    pub description: String,
    pub kind: &'static str,
}

fn inventory(app: &App) -> Vec<Entry> {
    let mut entries = BTreeMap::new();
    let valid = |s: &str| plugins::valid_name(s) && !s.ends_with('.');
    if let Some(servers) = app.settings["mcpServers"].as_object() {
        for (name, cfg) in servers {
            if valid(name)
                && plugins::Item::Server(name.clone()).enabled(&app.settings) == Some(true)
            {
                let description =
                    logger::strip_terminal_sequences(plugins::server_description(cfg))
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                entries.insert(
                    name.to_ascii_lowercase(),
                    Entry {
                        name: name.clone(),
                        description: description.chars().take(256).collect(),
                        kind: "Plugin",
                    },
                );
            }
        }
    }
    for (file, enabled, project) in app.skill_files() {
        let name = file.trim_end_matches(".md");
        if enabled && valid(name) {
            entries
                .entry(name.to_ascii_lowercase())
                .and_modify(|item| {
                    if item.kind == "Plugin" {
                        item.kind = "Plugin + Skill";
                    }
                })
                .or_insert_with(|| Entry {
                    name: name.to_owned(),
                    description: if project {
                        "Workspace instructions"
                    } else {
                        "Global instructions"
                    }
                    .into(),
                    kind: "Skill",
                });
        }
    }
    entries.into_values().collect()
}

#[derive(Default)]
pub(super) struct Picker {
    anchor: Option<usize>,
    items: Vec<Entry>,
    query: String,
    matches: Vec<usize>,
    dismissed: bool,
}

impl Picker {
    pub(super) fn visible(&self) -> impl Iterator<Item = &Entry> {
        self.matches.iter().map(|&i| &self.items[i])
    }
    pub(super) fn open(&self) -> bool {
        !self.dismissed && !self.matches.is_empty()
    }
}

pub(super) enum Suggestions {
    Mentions(usize),
    Files(Vec<String>),
}
impl Default for Suggestions {
    fn default() -> Self {
        Self::Files(Vec::new())
    }
}
impl Suggestions {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Mentions(n) => *n,
            Self::Files(files) => files.len(),
        }
    }
    pub(super) fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl App {
    // Keep the token rules in sync with plugins::scope, including punctuation.
    fn mention_token(&self) -> Option<(usize, &str)> {
        if self.mcp_prompt.is_some() || self.shell_focus || self.input_selection.is_some() {
            return None;
        }
        let before = self.input.get(..self.cursor)?;
        let token = before
            .rsplit(char::is_whitespace)
            .next()?
            .trim_start_matches(['(', '[']);
        let query = token.strip_prefix('@')?;
        if !query.is_empty() && !plugins::valid_name(query) {
            return None;
        }
        Some((before.len() - token.len(), query))
    }

    fn update_mentions(&mut self) {
        let Some((anchor, query)) = self.mention_token() else {
            self.mention_picker = Picker::default();
            return;
        };
        let fresh = self.mention_picker.anchor != Some(anchor);
        if !fresh && self.mention_picker.query == query {
            return;
        }
        let query = query.to_owned();
        if fresh {
            self.mention_picker.items = inventory(self);
        }
        let picker = &mut self.mention_picker;
        picker.anchor = Some(anchor);
        picker.query = query;
        picker.dismissed = false;
        picker.matches.clear();
        let needle = picker.query.to_ascii_lowercase();
        for prefix in [true, false] {
            for (index, entry) in picker.items.iter().enumerate() {
                let name = entry.name.to_ascii_lowercase();
                if name.starts_with(&needle) == prefix && name.contains(&needle) {
                    picker.matches.push(index);
                }
            }
        }
        self.suggestion_selected = 0;
    }

    pub(super) fn composer_suggestions(&mut self) -> Suggestions {
        self.update_mentions();
        if self.mention_picker.open() {
            Suggestions::Mentions(self.mention_picker.matches.len())
        } else {
            Suggestions::Files(self.file_suggestions())
        }
    }

    pub(super) fn handle_mention_key(&mut self, key: KeyEvent) -> bool {
        if !key.modifiers.is_empty()
            || !matches!(
                key.code,
                KeyCode::Up | KeyCode::Down | KeyCode::Tab | KeyCode::Enter | KeyCode::Esc
            )
        {
            return false;
        }
        self.update_mentions();
        let picker = &self.mention_picker;
        let Some(at) = picker.anchor.filter(|_| picker.open()) else {
            return false;
        };
        let n = picker.matches.len();
        let selected = self.suggestion_selected.min(n - 1);
        match key.code {
            KeyCode::Up => self.suggestion_selected = (selected + n - 1) % n,
            KeyCode::Down => self.suggestion_selected = (selected + 1) % n,
            KeyCode::Esc => self.mention_picker.dismissed = true,
            KeyCode::Tab | KeyCode::Enter => {
                let mut replacement = format!("@{}", picker.items[picker.matches[selected]].name);
                let suffix = &self.input[self.cursor..];
                let word = suffix.split_whitespace().next().unwrap_or("");
                let suffix = if suffix.starts_with(char::is_whitespace) {
                    suffix
                } else {
                    let rest = word.trim_end_matches(['.', ',', ':', ';', ')', ']', '!', '?']);
                    if plugins::valid_name(rest) {
                        &suffix[rest.len()..]
                    } else {
                        suffix
                    }
                };
                let end = self.input.len() - suffix.len();
                let advance = match suffix.chars().next() {
                    Some(' ') => 1,
                    Some(_) => 0,
                    None => {
                        replacement.push(' ');
                        0
                    }
                };
                if self.input.len() - (end - at) + replacement.len() > MAX_INPUT_BYTES {
                    self.status = "Input is limited to 64 KiB.".into();
                    return true;
                }
                self.replace_input_range(at, end, &replacement);
                self.cursor = at + replacement.len() + advance;
                self.suggestion_selected = 0;
                self.mention_picker = Picker::default();
                self.update_mentions();
                self.mention_picker.dismissed = true;
            }
            _ => unreachable!(),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::{KeyModifiers, render};
    use ratatui::{Terminal, backend::TestBackend};
    use serde_json::json;

    fn app() -> App {
        let mut app = App::new("Alex".into(), None, None, false, false);
        app.settings = json!({});
        plugins::with_builtin(&mut app.settings);
        app
    }
    fn press(app: &mut App, code: KeyCode) {
        assert!(app.handle_key(KeyEvent::new(code, KeyModifiers::NONE)));
    }

    #[test]
    fn exo_completion_renders_before_submit_without_connecting() {
        let mut app = app();
        app.insert_text("Use @eXo", false);
        let mut terminal = Terminal::new(TestBackend::new(53, 29)).unwrap();
        let f = terminal.draw(|f| render::draw(f, &mut app)).unwrap();
        let text = f
            .buffer
            .content
            .iter()
            .map(|c| c.symbol())
            .collect::<String>();
        assert!(
            text.contains("@exomotion")
                && text.contains("Local video editor")
                && text.contains("Plugin")
        );
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.input, "Use @exomotion ");
        assert_eq!(app.cursor, app.input.len());
        assert!(app.messages.is_empty() && !app.is_loading && app.history.is_empty());
        assert_eq!(app.plugin_health.summary("exomotion"), "unchecked");
    }

    #[test]
    fn picker_includes_enabled_skills_and_honors_escape_and_cursor() {
        let mut app = app();
        let cwd = std::env::temp_dir().join(super::super::session::create_id());
        let dir = cwd.join("skills");
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["exotest-a.md", "exotest-disabled.md"] {
            std::fs::write(dir.join(name), "Instructions").unwrap();
        }
        app.cwd = cwd.clone();
        app.settings["disabledSkills"] = json!(["exotest-disabled.md"]);
        app.settings["mcpServers"]["exotest-server"] = json!({"command":"unused"});
        app.settings["mcpServers"]["exotest-blocked"] = json!({"command":"unused"});
        app.settings["disabledMcp"] = json!(["exotest-blocked"]);
        app.insert_text("Ask @exotest please", false);
        app.cursor = "Ask @exotest".len();
        assert_eq!(app.composer_suggestions().len(), 2);
        assert_eq!(app.mention_picker.visible().next().unwrap().kind, "Skill");
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.input, "Ask @exotest please");
        assert!(app.composer_suggestions().is_empty());
        app.insert_text("-", false);
        press(&mut app, KeyCode::Up);
        assert_eq!(app.suggestion_selected, 1);
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Tab);
        assert_eq!(app.input, "Ask @exotest-a please");
        assert_eq!(&app.input[app.cursor..], "please");
        assert!(app.history.is_empty());
        std::fs::remove_dir_all(&cwd).unwrap();
    }

    #[test]
    fn email_addresses_and_shell_input_do_not_open_mentions() {
        let mut app = app();
        app.insert_text("john@exo", false);
        assert!(app.composer_suggestions().is_empty());
        app.insert_text(" @exo", false);
        app.shell_focus = true;
        assert!(app.composer_suggestions().is_empty());
    }
}
