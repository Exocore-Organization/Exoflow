//! Keep stable routing IDs in the picker. Labels and aliases can be duplicated
//! across servers, and filtering changes the meaning of a row number.
use super::{
    App, KeyCode, KeyEvent, KeyModifiers, Picker, PickerAction, PickerKind, providers, render,
};
use exoflow_sdk::providers::{self as sdk, Provider};

const MAX_SEARCH: usize = 256;

pub(super) struct Row {
    pub id: String,
    pub label: String,
    pub detail: String,
    search: String,
    discovered: Option<Provider>,
}

impl Row {
    fn local(id: String) -> Self {
        let label = render::display_model(&id).to_owned();
        let search = format!("{label} {id} exocore").to_lowercase();
        Self {
            search,
            id,
            label,
            detail: "Exocore".into(),
            discovered: None,
        }
    }
    fn provider(p: Provider, discovered: bool) -> Self {
        let id = p.id();
        let label = p.label().to_owned();
        let detail = if discovered {
            if label == p.model {
                String::new()
            } else {
                p.model.clone()
            }
        } else {
            p.name.clone()
        };
        Self {
            search: format!("{label} {} {id}", p.model).to_lowercase(),
            id,
            label,
            detail,
            discovered: discovered.then_some(p),
        }
    }
}

impl PickerKind {
    pub(super) fn model_list(self) -> bool {
        matches!(self, Self::Models | Self::Discovered)
    }
    pub(super) fn model_search(self) -> bool {
        self == Self::ModelSource || self.model_list()
    }
}

fn extend_query(query: &mut String, value: &str) {
    let room = MAX_SEARCH.saturating_sub(query.chars().count());
    query.extend(value.chars().filter(|c| !c.is_control()).take(room));
}

impl App {
    pub(super) fn active_model_label(&self) -> &str {
        self.model_label
            .as_deref()
            .unwrap_or_else(|| render::display_model(&self.model))
    }

    pub(super) fn refresh_model_label(&mut self) {
        self.cancel_window_lookup();
        let mut protocol = None;
        self.model_label = if self.model.starts_with("custom/") {
            // Keep the session's original routing ID if storage is temporarily
            // unavailable. Submission rechecks the catalog before starting work.
            let profile = sdk::find(&self.model);
            protocol = profile.as_ref().map(|p| p.protocol);
            // Refresh older saved selections too. No validation POST, picker
            // lock, or credential prompt for optional model metadata.
            if let Some(p) = profile.as_ref()
                && p.context.is_none()
                && sdk::exollmai::base_url(p).is_some()
                && p.model.contains('/')
                && let Ok(runtime) = tokio::runtime::Handle::try_current()
            {
                let requested = p.clone();
                let tx = self.events_tx.clone();
                self.window_lookup = Some(runtime.spawn(async move {
                    if let Some(window) = sdk::exollmai::discover_window(&requested).await {
                        let _ = tx.send(super::ChatEvent::ModelWindow(Box::new(requested), window));
                    }
                }));
            }
            Some(profile.map_or_else(|| "Unavailable · /models".into(), |p| p.label().to_owned()))
        } else {
            if !crate::settings::supported_source(&self.model) {
                self.model.clear();
            }
            None
        };
        self.thinking = if self.native_cards {
            Some(true)
        } else {
            super::thinking::mode(&self.model, protocol, &self.settings)
        };
    }

    pub(super) fn cancel_window_lookup(&mut self) {
        if let Some(job) = self.window_lookup.take() {
            job.abort();
        }
    }

    pub(super) fn context_heading(&self, budget: &super::context::Budget) -> String {
        if self.model == "deepseek-free" {
            format!(
                "History ~{}% · auto-compact at 85% · /compact",
                self.context_percent
            )
        } else {
            format!(
                "History ~{}% · {} window · {}",
                self.context_percent, budget.window, budget.source
            )
        }
    }

    pub(super) fn accept_model_window(&mut self, requested: Provider, window: usize) {
        // A late GET cannot change the destination, overwrite a newer
        // catalog declaration or recreate a removed profile.
        if self.state_reset || self.model != requested.id() || window == 0 {
            return;
        }
        let Some(mut active) = sdk::find(&self.model) else {
            return;
        };
        if active.endpoint != requested.endpoint
            || active.model != requested.model
            || active.key_env != requested.key_env
            || active.context.is_some()
            || sdk::exollmai::base_url(&active).is_none()
        {
            return;
        }
        active.context = Some(window);
        if sdk::exollmai::save_discovered(active).is_err() {
            return;
        }
        self.update_context_percent();
        let budget = super::context::Budget::new(&self.model, &self.settings, 0);
        let heading = self.context_heading(&budget);
        if let Some(panel) = &mut self.status_panel {
            panel.budget = budget;
        }
        if let Some(picker) = &mut self.picker
            && picker.kind == PickerKind::Context
        {
            picker.title = heading;
        }
    }

    fn installed_rows(&mut self, source: &str) {
        self.model_rows.clear();
        if source != "Custom providers" {
            self.model_rows.extend(
                exoflow_sdk::get_exocore_models()
                    .into_iter()
                    .map(Row::local),
            );
        }
        if source != "[Exocore]" {
            self.model_rows.extend(
                sdk::installed()
                    .into_iter()
                    .map(|p| Row::provider(p, false)),
            );
        }
    }

    pub(super) fn open_installed_models(&mut self, source: &str, query: &str) {
        self.installed_rows(source);
        let title = if source == "[Exocore]" {
            "Exocore models"
        } else {
            source
        };
        self.open_model_list(PickerKind::Models, title, query);
    }

    // Exercise the picker in public builds without installing a private provider.

    pub(super) fn open_discovered_models(&mut self, profiles: Vec<Provider>) {
        self.model_rows = profiles
            .into_iter()
            .map(|p| Row::provider(p, true))
            .collect();
        self.open_model_list(PickerKind::Discovered, "ExoLlmAI", "");
    }

    fn open_model_list(&mut self, kind: PickerKind, title: &str, query: &str) {
        let mut picker = Picker {
            kind,
            title: title.into(),
            options: Vec::new(),
            selected: 0,
            query: String::new(),
            multi_select: false,
        };
        extend_query(&mut picker.query, query);
        self.filter_models(&mut picker);
        self.multi_selected.clear();
        self.picker = Some(picker);
    }

    fn filter_models(&mut self, picker: &mut Picker) {
        let query = picker.query.to_lowercase();
        let terms = query.split_whitespace().collect::<Vec<_>>();
        picker.options = self
            .model_rows
            .iter()
            .filter(|row| terms.iter().all(|term| row.search.contains(term)))
            .map(|row| row.id.clone())
            .collect();
        picker.selected = picker
            .options
            .iter()
            .position(|id| *id == self.model)
            .unwrap_or(0);
        self.picker_ignore_enter_until = None;
    }

    pub(super) fn search_models(&mut self, picker: &mut Picker, value: &str) {
        if picker.kind == PickerKind::ModelSource {
            self.installed_rows("Installed models");
            picker.kind = PickerKind::Models;
            picker.title = "Installed models".into();
        }
        extend_query(&mut picker.query, value);
        self.filter_models(picker);
    }

    pub(super) fn model_key(&mut self, key: KeyEvent, picker: &mut Picker) -> PickerAction {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc if !picker.query.is_empty() => {
                picker.query.clear();
                self.filter_models(picker);
            }
            KeyCode::Esc if picker.kind.model_list() => {
                self.model_rows = Vec::new();
                picker.kind = PickerKind::ModelSource;
                picker.title = "Model source".into();
                picker.options = providers::sources();
                picker.selected = 0;
            }
            KeyCode::Backspace if picker.kind.model_list() => {
                picker.query.pop();
                self.filter_models(picker);
            }
            KeyCode::Char('u' | 'U') if control && picker.kind.model_list() => {
                picker.query.clear();
                self.filter_models(picker);
            }
            KeyCode::Char('s' | 'f') if control => self.search_models(picker, ""),
            KeyCode::Char(ch)
                if !key.modifiers.intersects(
                    KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER,
                ) =>
            {
                self.search_models(picker, ch.encode_utf8(&mut [0; 4]))
            }
            KeyCode::Home => picker.selected = 0,
            KeyCode::End => picker.selected = picker.options.len().saturating_sub(1),
            KeyCode::PageUp => picker.selected = picker.selected.saturating_sub(8),
            KeyCode::PageDown => {
                picker.selected = (picker.selected + 8).min(picker.options.len().saturating_sub(1))
            }
            _ => return self.navigate_picker(key, picker),
        }
        PickerAction::Keep
    }

    pub(super) fn choose_model(&mut self, kind: PickerKind, id: String) {
        let rows = std::mem::take(&mut self.model_rows);
        if !self.can_switch_model() {
            return;
        }
        if kind == PickerKind::Discovered {
            let Some(profile) = rows
                .into_iter()
                .find(|row| row.id == id)
                .and_then(|row| row.discovered)
            else {
                self.push_error("Model list changed. Refresh ExoLlmAI in /models.".into());
                return;
            };
            if let Err(error) = sdk::exollmai::save_discovered(profile) {
                self.push_error(format!("Could not save ExoLlmAI model: {error}"));
                return;
            }
        }
        self.select_model(id);
    }

    pub(super) fn can_switch_model(&mut self) -> bool {
        if self.validation.is_some() || self.is_loading {
            self.status = "Finish the request or press Esc before switching models".into();
            return false;
        }
        true
    }

    pub(super) fn select_model(&mut self, id: String) {
        if !self.can_switch_model() {
            return;
        }
        if !exoflow_sdk::get_models().contains(&id) {
            self.push_error("Model unavailable. Choose an installed model with /models.".into());
            return;
        }
        let mut settings = self.settings.clone();
        settings["model"] = serde_json::Value::String(id.clone());
        if let Err(error) = crate::settings::save(&settings) {
            self.push_error(format!("Could not save model selection: {error}"));
            return;
        }
        self.settings = settings;
        self.model = id;
        self.refresh_model_label();
        self.metrics.reset_connection();
        self.update_context_percent();
        self.status = format!("Switched to {}", self.active_model_label());
        self.persist_session();
    }
}

use crate::ui::{
    r#box::{fit, surface},
    theme::Theme,
};
use ratatui::{
    Frame,
    layout::{Margin, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

fn query_tail(query: &str, max: usize) -> &str {
    let mut used = 0;
    for (start, grapheme) in query.grapheme_indices(true).rev() {
        used += grapheme.width();
        if used > max {
            return &query[start + grapheme.len()..];
        }
    }
    query
}

pub(super) fn draw(frame: &mut Frame<'_>, area: Rect, picker: &Picker, app: &App, theme: Theme) {
    frame.render_widget(surface(theme.panel), area);
    let inner = area.inner(Margin::new(1, 0));
    if inner.is_empty() {
        return;
    }
    let w = usize::from(inner.width);
    let h = usize::from(inner.height);
    let normal = Style::default().fg(theme.text);
    let muted = Style::default().fg(theme.muted);
    let accent = Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD);
    let line = |y: usize| Rect::new(inner.x, inner.y + y as u16, inner.width, 1);
    let count = format!("{} / {}", picker.options.len(), app.model_rows.len());
    let title = fit(&picker.title, w.saturating_sub(count.width() + 1));
    frame.render_widget(
        Line::from(vec![
            Span::styled(title.clone(), accent),
            Span::styled(
                format!("{count:>pad$}", pad = w.saturating_sub(title.width())),
                muted,
            ),
        ]),
        line(0),
    );
    if h < 2 {
        return;
    }
    let search = if picker.query.is_empty() {
        let hint = "Search models by name or ID";
        Line::styled(fit(hint, w), muted)
    } else {
        Line::from(vec![
            Span::styled("› ", accent),
            Span::styled(query_tail(&picker.query, w.saturating_sub(3)), normal),
            Span::styled("▏", accent),
        ])
    };
    frame.render_widget(search, line(1));
    if h < 3 {
        return;
    }
    let top = 2;
    let stacked = 0;
    let visible = h.saturating_sub(top + stacked + 1).max(1);
    if picker.options.is_empty() {
        let text = if app.model_rows.is_empty() {
            "No models here · Esc for sources"
        } else {
            "No matches · Esc clears search"
        };
        frame.render_widget(Line::styled(text, normal), line(2));
    }
    let first = picker.selected.saturating_sub(visible - 1);
    for (i, id) in picker.options.iter().enumerate().skip(first).take(visible) {
        let Some(row) = app.model_rows.iter().find(|r| &r.id == id) else {
            continue;
        };
        let selected = i == picker.selected;
        let style = if selected {
            Style::default()
                .fg(crate::ui::theme::contrast_ink(theme.accent))
                .bg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            normal
        };
        let marker = if *id == app.model {
            "✓ "
        } else if selected {
            "› "
        } else {
            "  "
        };
        let detail = fit(&row.detail, w.saturating_sub(6) / 2);
        let name = fit(&row.label, w.saturating_sub(3 + detail.width()));
        let gap = " ".repeat(w.saturating_sub(2 + name.width() + detail.width()));
        frame.render_widget(
            Line::from(vec![
                Span::styled(format!("{marker}{name}{gap}"), style),
                Span::styled(detail, if selected { style } else { muted }),
            ]),
            line(i - first + top),
        );
    }
    if h >= 4 {
        let hint = if !picker.query.is_empty() {
            "↑↓ move · Enter use · Esc clear"
        } else {
            "↑↓ move · Enter use · Esc back"
        };
        frame.render_widget(Line::styled(hint, muted), line(h - 1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn profile(name: &str, model: &str, label: &str) -> Provider {
        serde_json::from_value(json!({
            "name": format!("exollmai-{name}"), "protocol":"chat",
            "model":model,"display_name":label,"tools":true,"context":32768,
            "endpoint":"https://catalog.invalid/v1/chat/completions"
        }))
        .unwrap()
    }

    fn press(app: &mut App, key: KeyCode) {
        assert!(app.handle_key(KeyEvent::new(key, KeyModifiers::NONE)));
    }

    #[test]
    fn discovered_search_keeps_distinct_ids_and_handles_empty_results() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        app.open_discovered_models(vec![
            profile("a", "one/fast", "Writer"),
            profile("b", "two/mid", "Coder"),
            profile("c", "three/max", "Coder"),
        ]);
        for c in "CoDeR".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert_eq!(
            app.picker.as_ref().unwrap().options,
            ["custom/exollmai-b", "custom/exollmai-c"]
        );
        press(&mut app, KeyCode::Down);
        assert_eq!(app.picker.as_ref().unwrap().selected, 1);
        press(&mut app, KeyCode::Char('x'));
        press(&mut app, KeyCode::Enter);
        assert!(app.picker.as_ref().unwrap().options.is_empty());
        press(&mut app, KeyCode::Backspace);
        assert_eq!(app.picker.as_ref().unwrap().selected, 0);
        for c in " max".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        assert_eq!(app.picker.as_ref().unwrap().options, ["custom/exollmai-c"]);
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.picker.as_ref().unwrap().options.len(), 3);
        press(&mut app, KeyCode::Esc);
        assert_eq!(app.picker.as_ref().unwrap().kind, PickerKind::ModelSource);
        assert_eq!(query_tail("long ✨猫", 4), "✨猫");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn discovered_selection_saves_and_activates_without_a_chat_request() {
        // Run with a disposable HOME in another process. No Tokio runtime or
        // server is present. Spawning a validation POST would panic here.
        const CHILD: &str = "EXOFLOW_TEST_CATALOG_DIR";
        let Some(dir) = std::env::var_os(CHILD) else {
            let root = std::env::temp_dir().join(format!(
                "exoflow-select-{}",
                super::super::session::create_id()
            ));
            std::fs::create_dir(&root).unwrap();
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "discovered_selection_saves_and_activates_without_a_chat_request",
                    "--nocapture",
                ])
                .current_dir(&root)
                .env(CHILD, &root)
                .env("HOME", &root)
                .output()
                .unwrap();
            std::fs::remove_dir_all(root).unwrap();
            assert!(
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        };
        let root = std::path::PathBuf::from(dir);
        assert_eq!(std::env::current_dir().unwrap(), root);
        assert!(
            root.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("exoflow-select-")
        );
        assert_eq!(
            exoflow_sdk::config::config_dir(),
            root.join("exocore/exoflow")
        );
        assert_eq!(
            exoflow_sdk::config::provider_dir(),
            root.join("exocore/exFlow")
        );
        let mut app = App::new("Ada".into(), None, None, false, false);
        let session = app.session_id.clone();
        let history = vec![json!({"role":"user","content":"Keep this message"})];
        app.history = history.clone();
        app.open_discovered_models(vec![
            profile("other", "a/alpha", "Other"),
            profile("code", "b/dev", "Code Studio"),
        ]);
        for c in "studio".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        press(&mut app, KeyCode::Enter);
        let id = "custom/exollmai-code";
        assert_eq!(app.model, id);
        assert_eq!(app.settings["model"], id);
        assert_eq!(app.status, "Switched to Code Studio");
        assert!(app.validation.is_none() && app.turn.is_none() && app.picker.is_none());
        assert!(app.messages.is_empty());
        assert_eq!(app.history, history);
        assert_eq!(sdk::installed().len(), 1);
        let mut selected = sdk::find(id).unwrap();
        assert_eq!(selected.model, "b/dev");
        // An older profile with no window gets a background detail result.
        // A mismatched destination or a later duplicate cannot alter it.
        selected.context = None;
        sdk::exollmai::save_discovered(selected.clone()).unwrap();
        let mut other = selected.clone();
        other.endpoint = "https://another.invalid/v1/chat/completions".into();
        app.accept_model_window(other, 262144);
        assert_eq!(sdk::find(id).unwrap().context, None);
        app.submit("/context".into());
        app.handle_chat_event(super::super::ChatEvent::ModelWindow(
            Box::new(selected.clone()),
            262144,
        ));
        assert!(app.picker.as_ref().unwrap().title.contains("256000 window"));
        app.accept_model_window(selected, 8192);
        assert_eq!(sdk::find(id).unwrap().context, Some(262144));
        let mut restored = App::new("Ada".into(), None, Some(session.clone()), false, false);
        assert_eq!(restored.model, id);
        assert_eq!(restored.active_model_label(), "Code Studio");
        restored.submit("/models search studio".into());
        assert_eq!(restored.picker.as_ref().unwrap().options, [id]);
        press(&mut restored, KeyCode::Enter);
        restored.submit("/settings model custom/unknown".into());
        assert_eq!(restored.model, id);
        assert_eq!(restored.settings["model"], id);
        let explicit = App::new(
            "Ada".into(),
            Some("ollama/explicit".into()),
            Some(session),
            false,
            false,
        );
        assert_eq!(explicit.model, "ollama/explicit");

        // A changed target cannot silently take over a saved ID.
        app.open_discovered_models(vec![profile("code", "other/target", "Wrong")]);
        press(&mut app, KeyCode::Enter);
        assert_eq!(sdk::find(id).unwrap().model, "b/dev");
        assert_eq!(app.model, id);
        std::fs::remove_file(root.join("exocore/exFlow/providers.json")).unwrap();
        app.submit("Read #src/".into());
        assert_eq!(app.input, "Read #src/");
        assert!(app.turn.is_none());
    }
}
