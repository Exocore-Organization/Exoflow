//! An agent preference. Reasoning effort remains a separate provider capability.
use super::{App, PickerKind, settings};
use exoflow_sdk::providers::Protocol;
use serde_json::{Value, json};

pub(super) const GUIDANCE: &str = "\nFor complex tasks, plan before acting, check paths and permissions, avoid duplicate actions and check the result against the user's constraints. In the final answer briefly explain important decisions and what you verified. Keep private reasoning out of the reply. Answer simple questions directly.";

pub(super) fn mode(model: &str, protocol: Option<Protocol>, settings: &Value) -> Option<bool> {
    // The agent's planning profile works even without a provider reasoning API.
    (protocol.is_some() || !model.is_empty())
        .then(|| settings["thinking"][model].as_bool().unwrap_or(true))
}

// Display-only metadata. Never include this in provider history or checkpoints.
#[derive(Debug, Clone)]
pub(super) struct Phase {
    pub start: std::time::Instant,
    pub elapsed: Option<std::time::Duration>,
    pub signaled: bool,
    pub outcome: &'static str,
}

impl App {
    pub(super) fn thinking_command(&mut self, arg: &str) {
        if self.native_cards {
            self.thinking = Some(true);
            self.push_info(
                "Thinking is always on in the app. Use /effort to adjust supported models.".into(),
            );
            return;
        }
        if self.thinking.is_none() {
            self.push_info("Select a model first.".into());
            return;
        }
        if self.is_loading {
            self.status = "Finish this turn before changing Thinking".into();
            return;
        }
        let on = match arg.trim().to_ascii_lowercase().as_str() {
            "" => {
                self.open_picker(
                    PickerKind::Thinking,
                    "Thinking · Agent profile",
                    vec!["On".into(), "Off".into()],
                    false,
                );
                if let Some(picker) = &mut self.picker {
                    picker.selected = usize::from(self.thinking != Some(true));
                }
                return;
            }
            "on" => true,
            "off" => false,
            _ => {
                self.push_error("Use /thinking on or /thinking off.".into());
                return;
            }
        };
        let mut next = self.settings.clone();
        if !next["thinking"].is_object() {
            next["thinking"] = json!({});
        }
        next["thinking"][&self.model] = json!(on);
        if let Err(e) = settings::save(&next) {
            self.push_error(format!("Could not save Thinking preference: {e}"));
            return;
        }
        self.settings = next;
        self.thinking = Some(on);
        self.status = format!(
            "Thinking {} · {}",
            if on { "on" } else { "off" },
            self.active_model_label()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::{KeyCode, KeyEvent, KeyModifiers};

    #[test]
    fn preference_is_per_model_and_cancelling_preserves_it() {
        let mut app = App::new(
            "Alex".into(),
            Some("deepseek-free".into()),
            None,
            false,
            false,
        );
        app.settings["thinking"] = json!({"deepseek-free":false});
        app.refresh_model_label();
        assert_eq!(app.thinking, Some(false));
        assert_eq!(mode("chatgpt-free", None, &app.settings), Some(true));
        assert_eq!(
            mode("custom/ordinary", Some(Protocol::Chat), &app.settings),
            Some(true)
        );
        app.submit("/thinking".into());
        assert_eq!(app.picker.as_ref().unwrap().selected, 1);
        for key in [KeyCode::Up, KeyCode::Esc] {
            app.handle_key(KeyEvent::new(key, KeyModifiers::NONE));
        }
        assert!(app.picker.is_none());
        assert_eq!(app.thinking, Some(false));
    }
}
