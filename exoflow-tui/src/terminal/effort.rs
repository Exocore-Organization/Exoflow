//! Model-specific choices. A behavior profile changes the prompt only.
use super::*;
use crate::ui::{
    r#box::{fit, surface},
    rgb::{blend, effort_color},
    theme::Theme,
};
use exoflow_sdk::providers;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
};

fn profile(model: &str) -> bool {
    matches!(model, "deepseek-free" | "chatgpt-free")
}
fn levels(model: &str) -> Vec<String> {
    if profile(model) {
        return ["low", "medium", "high"].map(str::to_owned).into();
    }
    providers::find(model)
        .map(|p| p.levels())
        .unwrap_or_default()
}
pub(super) fn apply(model: &str, settings: &Value, system: &mut String) -> Option<String> {
    let choice = settings["effort"][model].as_str()?;
    if !profile(model) {
        return levels(model).into_iter().find(|s| s == choice);
    }
    system.push_str(match choice {
        "low" => "\nBe concise. Use only the tools necessary for this task.",
        "medium" => "\nBalance concision with explanation. Verify the requested outcome.",
        "high" => {
            "\nPlan complex work, take the first necessary action in this turn and verify results thoroughly before reporting."
        }
        _ => "",
    });
    None
}
fn set_choice(settings: &mut Value, model: &str, value: &str) {
    if !settings["effort"].is_object() {
        settings["effort"] = json!({});
    }
    if let Some(map) = settings["effort"].as_object_mut() {
        if value == "default" {
            map.remove(model);
        } else {
            map.insert(model.to_owned(), json!(value));
        }
    }
}

impl App {
    pub(super) fn effort_choice(&self) -> Option<&str> {
        self.session_effort
            .get(&self.model)
            .map(String::as_str)
            .or_else(|| self.settings["effort"][&self.model].as_str())
            .filter(|level| *level != "default")
    }

    // Overlay at request time so saving unrelated preferences cannot leak a temporary choice.
    pub(super) fn request_settings(&self) -> Value {
        let mut request = self.settings.clone();
        if let Some(level) = self.session_effort.get(&self.model) {
            set_choice(&mut request, &self.model, level);
        }
        request
    }

    pub(super) fn effort_snapshot(&self) -> Value {
        let options = levels(&self.model);
        if options.is_empty() {
            return Value::Null;
        }
        let selected = self
            .effort_choice()
            .filter(|value| options.iter().any(|s| s == value))
            .unwrap_or("default");
        json!({"selected":selected,"profile":profile(&self.model),"levels":options})
    }

    pub(super) fn effort_status(&self) -> String {
        let choices = levels(&self.model);
        if choices.is_empty() {
            return "Effort unavailable".into();
        }
        let current = self
            .effort_choice()
            .filter(|v| choices.iter().any(|s| s == v))
            .unwrap_or("default");
        let label = if profile(&self.model) {
            "Behavior profile"
        } else {
            "Native effort"
        };
        let scope = if self.session_effort.contains_key(&self.model) {
            " · session"
        } else {
            ""
        };
        format!("{label} · {current}{scope}")
    }

    pub(super) fn effort_command(&mut self, arg: &str) {
        let mut choices = levels(&self.model);
        if choices.is_empty() {
            self.push_info("This model has no declared effort levels.".into());
            return;
        }
        // Default is a reset action, not an extra level beyond the model's maximum.
        choices.push("default".into());
        if arg.is_empty() {
            let selected = self
                .effort_choice()
                .and_then(|v| choices.iter().position(|s| s == v))
                .unwrap_or_else(|| {
                    if self.native_cards {
                        choices.len() - 1
                    } else {
                        0
                    }
                });
            self.open_picker(PickerKind::Effort, self.effort_status(), choices, false);
            if let Some(picker) = &mut self.picker {
                picker.selected = selected;
            }
            return;
        }
        let value = arg.to_ascii_lowercase();
        if !choices.contains(&value) {
            self.push_error(format!("Available choices · {}", choices.join(", ")));
            return;
        }
        let mut next = self.settings.clone();
        set_choice(&mut next, &self.model, &value);
        if let Err(error) = settings::save(&next) {
            self.push_error(format!("Could not save effort · {error}"));
            return;
        }
        self.session_effort.remove(&self.model);
        self.settings = next;
        self.push_info(self.effort_status());
    }

    pub(super) fn effort_key(&mut self, key: KeyEvent, picker: &mut Picker) -> PickerAction {
        let reset = picker.options.len().saturating_sub(1);
        let max = reset.saturating_sub(1);
        match key.code {
            KeyCode::Left | KeyCode::Up => picker.selected = picker.selected.saturating_sub(1),
            KeyCode::Right | KeyCode::Down => {
                picker.selected = if picker.selected == reset {
                    0
                } else {
                    (picker.selected + 1).min(max)
                };
            }
            KeyCode::Home => picker.selected = 0,
            KeyCode::End => picker.selected = max,
            KeyCode::Char('d') if key.modifiers.is_empty() => picker.selected = reset,
            KeyCode::Char('s') if key.modifiers.is_empty() => {
                if let Some(option) = picker.options.get(picker.selected) {
                    self.session_effort
                        .insert(self.model.clone(), option.clone());
                    self.push_info(self.effort_status());
                }
                return PickerAction::Close;
            }
            _ => return self.navigate_picker(key, picker),
        }
        PickerAction::Keep
    }
}

fn hint(level: &str, behavior: bool) -> &'static str {
    match (level, behavior) {
        ("low", true) => "Short answers and essential tools",
        ("medium", true) => "Balanced answers and verification",
        ("high", true) => "Plan and check edge cases",
        ("xhigh", true) => "Compare approaches and test failure cases",
        ("max", true) => "Verify end to end and check regressions",
        ("low", _) => "Favor a faster response",
        ("medium", _) => "Balance speed and reasoning",
        ("high", _) => "Reason further on complex work",
        ("xhigh", _) => "Deeper reasoning may take longer",
        ("max", _) => "Highest setting · more tokens",
        _ => "Default · clear the effort override",
    }
}

// All declared level names are short ASCII labels, ordered by the SDK.
fn slider<'a>(
    options: &'a [String],
    selected: usize,
    width: usize,
    theme: Theme,
) -> (Line<'a>, Line<'a>) {
    let count = options.len();
    let labels_fit = width >= count * 7 && selected < count;
    let centers: Vec<usize> = (0..count)
        .map(|i| (2 * i + 1) * width / (2 * count))
        .collect();
    let colors: Vec<_> = options
        .iter()
        .map(|level| effort_color(level, theme))
        .collect();
    let mut track = vec![Span::raw(" ".repeat(centers[0]))];
    let mut labels = Vec::new();
    let mut offset = 0;
    for (i, &x) in centers.iter().enumerate() {
        let active = i == selected;
        let style = if active {
            Style::default().fg(colors[i]).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(colors[i])
        };
        if i > 0 {
            let segment = x - centers[i - 1];
            for step in 1..segment {
                let c = blend(colors[i - 1], colors[i], (step * 255 / segment) as u8);
                track.push(Span::styled("─", Style::default().fg(c)));
            }
        }
        track.push(Span::styled(if active { "▲" } else { "●" }, style));
        if labels_fit {
            let start = x - options[i].len() / 2;
            labels.push(Span::raw(" ".repeat(start.saturating_sub(offset))));
            labels.push(Span::styled(options[i].as_str(), style));
            offset = start + options[i].len();
        }
    }
    let row = if labels_fit {
        Line::from(labels)
    } else {
        let name = options
            .get(selected)
            .map(String::as_str)
            .unwrap_or("default");
        Line::styled(
            name,
            Style::default()
                .fg(effort_color(name, theme))
                .add_modifier(Modifier::BOLD),
        )
        .centered()
    };
    (Line::from(track), row)
}

pub(super) fn draw(frame: &mut Frame<'_>, area: Rect, picker: &Picker, model: &str, theme: Theme) {
    let Some((_, levels)) = picker.options.split_last() else {
        return;
    };
    let Some(level) = picker.options.get(picker.selected) else {
        return;
    };
    if area.is_empty() || levels.is_empty() {
        return;
    }
    frame.render_widget(surface(theme.panel), area);
    let pad = if area.width >= 40 {
        2
    } else if area.width >= 12 {
        1
    } else {
        0
    };
    let width = (area.width - 2 * pad).min(68);
    let row = |y| Rect::new(area.x + pad, area.y + y, width, 1);
    let height = area.height;
    let size = usize::from(width);
    let color = effort_color(level, theme);
    let bold = Style::default().fg(color).add_modifier(Modifier::BOLD);
    if height < 3 || width < 10 {
        frame.render_widget(Line::styled(fit(level, size), bold), row(0));
        return;
    }
    let top = u16::from(height >= 8);
    let track_y = top + u16::from(height >= 4) + u16::from(height >= 7);
    if height >= 4 {
        let mut title = Line::raw(fit(&picker.title, size)).style(Style::default().fg(theme.text));
        if title.width() + 9 <= size {
            title.spans.insert(
                0,
                Span::styled(
                    "Effort   ",
                    Style::default()
                        .fg(theme.accent)
                        .add_modifier(Modifier::BOLD),
                ),
            );
        }
        frame.render_widget(title, row(top));
    }
    let (track, labels) = slider(levels, picker.selected, size, theme);
    frame.render_widget(track, row(track_y));
    frame.render_widget(labels, row(track_y + 1));
    if height >= 5 {
        let caption = hint(level, profile(model));
        frame.render_widget(
            Line::styled(fit(caption, size), Style::default().fg(theme.text)),
            row(track_y + 2),
        );
    }
    let help = [
        "← → adjust   Enter save   s session   d reset   Esc",
        "↔ Enter save  s session  d reset  Esc",
        "↔ Enter save  s session  d reset",
        "↔ Enter save  s session",
        "↔ Enter  s  Esc",
        "↔ Enter",
    ]
    .into_iter()
    .find(|s| s.chars().count() <= size)
    .unwrap_or_default();
    let shortcuts = help.split_inclusive(' ').map(|word| {
        let fg = match word.trim() {
            "←" | "→" | "↔" | "s" | "d" | "Esc" | "Enter" => theme.text,
            _ => theme.muted,
        };
        Span::styled(word, Style::default().fg(fg))
    });
    frame.render_widget(Line::from_iter(shortcuts), row(height - 1));
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn behavior_is_not_native() {
        let mut prompt = String::new();
        assert_eq!(
            apply(
                "deepseek-free",
                &json!({"effort":{"deepseek-free":"high"}}),
                &mut prompt
            ),
            None
        );
        assert!(prompt.contains("verify"));
        assert!(levels("unregistered/unknown").is_empty());
        assert!(levels("chatgpt-free").iter().all(|v| v != "max"));
    }

    fn app() -> App {
        let mut app = App::new(
            "Ada".into(),
            Some("deepseek-free".into()),
            None,
            false,
            false,
        );
        app.settings["effort"] = json!({"deepseek-free": "medium", "chatgpt-free":"high"});
        app
    }

    fn key(app: &mut App, code: KeyCode) {
        assert!(app.handle_key(KeyEvent::new(code, KeyModifiers::NONE)));
    }

    #[test]
    fn effort_preview_is_bounded_and_cancel_is_safe() {
        let mut app = app();
        app.effort_command("");
        assert_eq!(app.picker.as_ref().unwrap().selected, 1);
        key(&mut app, KeyCode::Right);
        key(&mut app, KeyCode::Down);
        assert_eq!(app.picker.as_ref().unwrap().selected, 2);
        key(&mut app, KeyCode::Left);
        key(&mut app, KeyCode::Up);
        key(&mut app, KeyCode::Up);
        assert_eq!(app.picker.as_ref().unwrap().selected, 0);
        key(&mut app, KeyCode::Esc);
        assert!(app.picker.is_none());
        assert_eq!(app.effort_choice(), Some("medium"));
        app.effort_command("");
        key(&mut app, KeyCode::Char('d'));
        app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert_eq!(app.effort_choice(), Some("medium"));
        assert!(app.picker.is_none());
    }

    #[test]
    fn effort_session_overrides_only_outgoing_requests() {
        let mut app = app();
        let saved = app.settings.clone();
        app.effort_command("");
        key(&mut app, KeyCode::Right);
        key(&mut app, KeyCode::Char('s'));
        assert!(app.picker.is_none());
        assert_eq!(app.effort_choice(), Some("high"));
        assert!(app.effort_status().contains("session"));
        assert_eq!(app.request_settings()["effort"]["deepseek-free"], "high");
        app.effort_command("");
        key(&mut app, KeyCode::Char('d'));
        key(&mut app, KeyCode::Char('s'));
        assert_eq!(app.effort_choice(), None);
        assert!(app.request_settings()["effort"]["deepseek-free"].is_null());
        assert_eq!(app.settings, saved);
        app.model = "chatgpt-free".into();
        assert_eq!(app.effort_choice(), Some("high"));
        assert_eq!(app.request_settings(), saved);
    }

    #[test]
    fn effort_spectrum_uses_only_declared_stops_and_distinct_colors() {
        let theme = crate::ui::theme::resolve("exocore", &Value::Null);
        let choices = ["low", "medium", "high", "xhigh", "max"].map(String::from);
        let (track, labels) = slider(&choices, 3, 48, theme);
        assert_eq!(track.to_string().matches('▲').count(), 1);
        assert_eq!(
            labels.to_string().split_whitespace().collect::<Vec<_>>(),
            choices
        );
        let mut stops = Vec::new();
        for label in labels
            .spans
            .into_iter()
            .filter(|s| !s.content.trim().is_empty())
        {
            assert!(!stops.contains(&label.style.fg));
            stops.push(label.style.fg);
            assert_eq!(
                label.style.add_modifier.contains(Modifier::BOLD),
                label.content == "xhigh"
            );
        }
        let (track, labels) = slider(&choices[1..=1], 0, 12, theme);
        assert_eq!(track.to_string().trim(), "▲");
        assert_eq!(labels.to_string().trim(), "medium");
        let (_, labels) = slider(&choices, 4, 18, theme);
        assert_eq!(labels.to_string(), "max");
    }

    #[test]
    fn effort_marker_survives_reduced_color_and_narrow_layouts() {
        use crate::ui::theme::{Depth, resolve};
        use ratatui::{Terminal, backend::TestBackend};
        let theme = resolve("exocore", &Value::Null);
        let mut app = app();
        app.effort_command("");
        for (w, h) in [(1, 1), (9, 2), (18, 3), (24, 4), (38, 8), (92, 8)] {
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            let frame = t
                .draw(|f| {
                    draw(f, f.area(), app.picker.as_ref().unwrap(), &app.model, theme);
                    Depth::Mono.apply(f, theme);
                })
                .unwrap();
            let text = frame
                .buffer
                .content
                .iter()
                .map(|c| c.symbol())
                .collect::<String>();
            if h >= 3 {
                assert!(text.contains("medium") && text.contains('▲'));
                assert!(!text.contains("xhigh") && !text.contains("max"));
            }
            if h >= 5 {
                assert!(text.contains("Behavior profile · medium"));
            }
        }
    }
}
