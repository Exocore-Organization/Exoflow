//! Keep provider secrets in the masked login field, never in slash commands.
use super::{App, ChatEvent, PickerKind, exo_login::Login};
use exoflow_sdk::providers::{self, Provider};
use tokio_util::sync::CancellationToken;

pub(super) fn sources() -> Vec<String> {
    [
        "[Exocore]",
        "[ExoLlmAI]",
        "Installed models",
        "Custom providers",
        "Add model",
    ]
    .map(str::to_owned)
    .into()
}

impl App {
    pub(super) fn model_source(&mut self, selected: &str) {
        match selected {
            "[ExoLlmAI]" => {
                let mut choices = vec!["Local instance".into(), "Hosted instance".into()];
                match providers::exollmai::saved_urls() {
                    Ok(urls) => choices.extend(urls),
                    Err(_) => self.push_error("Could not read saved ExoLlmAI connections.".into()),
                }
                self.open_picker(
                    PickerKind::ExoLocation,
                    "Connect to ExoLlmAI",
                    choices,
                    false,
                );
            }
            "Installed models" | "Custom providers" | "[Exocore]" => {
                self.open_installed_models(selected, "");
            }
            "Add model" => {
                self.input = "/models add ".into();
                self.cursor = self.input.len();
                self.status = "name protocol URL model [tools] · key entered next".into();
            }
            _ => {}
        }
    }
    pub(super) fn register_model(&mut self, args: &str) {
        let mut parts = args.split_whitespace().collect::<Vec<_>>();
        let tools = parts.len() > 4 && parts.last() == Some(&"tools");
        if tools {
            parts.pop();
        }
        if !(4..=5).contains(&parts.len()) {
            self.push_error("Use /models add <name> <protocol> <URL> <model> [key, EXOFLOW_KEY_NAME or -] [tools]. Enter a secret only at the masked prompt.".into());
            return;
        }
        let Ok(protocol) = serde_json::from_value(serde_json::Value::String(parts[1].into()))
        else {
            self.push_error("Choose chat, anthropic, responses or exocore.".into());
            return;
        };
        let (prompt, key_env) = match parts.get(4).copied() {
            None | Some("key") => (true, None),
            Some("-") => (false, None),
            Some(name)
                if name.starts_with("EXOFLOW_")
                    && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') =>
            {
                (false, Some(name.to_owned()))
            }
            _ => {
                self.push_error("Omit the key to enter it in a masked field, or use an environment variable name such as EXOFLOW_PROVIDER_KEY.".into());
                return;
            }
        };
        let provider = Provider {
            name: parts[0].into(),
            display_name: None,
            protocol,
            endpoint: parts[2].into(),
            model: parts[3].into(),
            key_env,
            session_auth: false,
            tools,
            context: None,
            effort: vec![],
        };
        if prompt {
            if self.can_check_provider(&provider) {
                self.exo_login = Some(Login::registration(provider));
            }
        } else {
            self.check_provider(provider);
        }
    }
    fn can_check_provider(&mut self, provider: &Provider) -> bool {
        if let Err(e) = provider.validate() {
            self.push_error(e.to_string());
            return false;
        }
        if self.validation.is_some() || self.is_loading || self.exo_login.is_some() {
            self.push_error("Finish the active request before checking a model.".into());
            return false;
        }
        true
    }
    pub(super) fn check_provider(&mut self, provider: Provider) {
        self.check_provider_with_key(provider, None);
    }

    pub(super) fn check_provider_with_key(&mut self, provider: Provider, key: Option<String>) {
        if !self.can_check_provider(&provider) {
            return;
        }
        let cancel = CancellationToken::new();
        self.validation = Some(cancel.clone());
        let sender = self.events_tx.clone();
        self.status = "Checking model with a short test request · Esc cancels".into();
        tokio::spawn(async move {
            let id = provider.id();
            let handler = super::exo_login::handler(&sender);
            let result = providers::register_with_key(provider, cancel, Some(handler), key)
                .await
                .map(|_| id)
                .map_err(|e| e.to_string());
            let _ = sender.send(ChatEvent::ProviderChecked(result));
        });
    }
}
