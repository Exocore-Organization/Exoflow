//! Provider login has its own input buffer. The composer, history, settings,
//! transcript and event queue must never receive a credential.
use super::{App, ChatEvent, KeyCode, KeyEvent, KeyModifiers};
use exoflow_sdk::providers::{
    self, Provider,
    exollmai::{self, DiscoveryError},
};
use tokio_util::sync::CancellationToken;

pub(super) type Discovery = Result<Vec<Provider>, DiscoveryError>;

pub(super) fn handler(sender: &super::events::EventSender) -> exollmai::LoginHandler {
    let sender = sender.clone();
    std::sync::Arc::new(move |request| {
        let _ = sender.send(ChatEvent::ExoLogin(request));
    })
}

const OPTIONAL_KEY: &str = "Blank tries saved key";

enum Action {
    Discover,
    Register(Provider),
    Reply {
        custom: bool,
        reply: tokio::sync::oneshot::Sender<String>,
    },
}

pub(super) struct Login {
    pub base: String,
    secret: String,
    pub notice: &'static str,
    pending: Option<String>,
    attempted: bool,
    action: Action,
    invalid: bool,
    key_env: Option<String>,
    attempt: std::sync::Arc<exollmai::PendingLogin>,
}

impl Login {
    pub(super) fn new(base: String, pending: Option<String>) -> Self {
        Self {
            base,
            secret: String::new(),
            notice: "Enter your API key",
            pending,
            attempted: false,
            action: Action::Discover,
            invalid: false,
            key_env: None,
            attempt: Default::default(),
        }
    }

    pub(super) fn registration(provider: Provider) -> Self {
        let mut login = Self::new(provider.endpoint.clone(), None);
        login.action = Action::Register(provider);
        login.notice = OPTIONAL_KEY;
        login
    }

    fn replying(&self) -> bool {
        matches!(self.action, Action::Reply { .. })
    }

    pub fn custom(&self) -> bool {
        matches!(
            self.action,
            Action::Register(_) | Action::Reply { custom: true, .. }
        )
    }

    pub fn submitting_chat(&self) -> bool {
        self.pending.is_some()
    }

    pub fn masked(&self) -> String {
        "•".repeat(self.secret.len().min(24))
    }

    pub fn insert(&mut self, text: &str) {
        if self.secret.len().saturating_add(text.len()) > 4096
            || !text.bytes().all(|b| b.is_ascii_graphic())
        {
            self.secret.clear();
            self.invalid = true;
            self.notice = "Use one key with no spaces";
            return;
        }
        if self.invalid && !text.is_empty() {
            self.invalid = false;
            self.notice = if matches!(self.action, Action::Register(_)) {
                OPTIONAL_KEY
            } else {
                "Enter your API key"
            };
        }
        self.secret.push_str(text);
    }
}

impl App {
    pub(super) fn prompt_for_request(&mut self, request: exollmai::LoginRequest) {
        if request.reply.is_closed() || self.exo_login.is_some() {
            return;
        }
        let mut login = Login::new(request.base, None);
        login.notice = if request.rejected {
            "Key rejected · try again"
        } else {
            "Chat requires an API key"
        };
        login.action = Action::Reply {
            custom: request.custom,
            reply: request.reply,
        };
        self.exo_login = Some(login);
    }

    pub(super) fn dismiss_request_login(&mut self) {
        if self.exo_login.as_ref().is_some_and(Login::replying) {
            self.exo_login = None;
        }
    }

    pub(super) fn discovery_in_progress(&self) -> bool {
        self.validation.is_some()
            && self
                .exo_login
                .as_ref()
                .is_some_and(|l| matches!(l.action, Action::Discover))
    }

    pub(super) fn discover_exollmai(&mut self, args: &str) {
        if self.validation.is_some() || self.is_loading {
            self.push_error("Finish the active request before connecting.".into());
            return;
        }
        let mut fields = args.split_whitespace();
        let Ok(url) = providers::validated_endpoint(fields.next().unwrap_or(exollmai::LOCAL))
        else {
            self.push_error("Use HTTPS or loopback HTTP without credentials or a query.".into());
            return;
        };
        let env = fields.next().map(str::to_owned);
        if fields.next().is_some()
            || env.as_deref().is_some_and(|name| {
                !name.starts_with("EXOFLOW_")
                    || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
        {
            self.push_error("Use /models exollmai URL [EXOFLOW_KEY_NAME]. Only enter a key in the masked prompt.".into());
            return;
        }
        self.exo_login = Some(Login::new(url.as_str().trim_end_matches('/').into(), None));
        self.start_discovery(env);
    }

    fn start_discovery(&mut self, env: Option<String>) {
        let Some(login) = self.exo_login.as_mut() else {
            return;
        };
        let base = login.base.clone();
        let key = std::mem::take(&mut login.secret);
        let saved_env = login.key_env.clone();
        login.attempt = Default::default();
        let attempt = login.attempt.clone();
        login.attempted = env.is_some() || !key.is_empty();
        let sender = self.events_tx.clone();
        let cancel = CancellationToken::new();
        self.validation = Some(cancel.clone());
        tokio::spawn(async move {
            let result = tokio::select! {
                biased;
                _ = cancel.cancelled() => None,
                result = async {
                    if key.is_empty() {
                        exollmai::discover(&base, env).await
                    } else {
                        attempt.verify(&base,saved_env,key).await
                    }
                } => Some(result),
            };
            let _ = sender.send(ChatEvent::Discovered(result));
        });
    }

    pub(super) fn handle_login_key(&mut self, key: KeyEvent, interrupt: bool) -> bool {
        if interrupt || key.code == KeyCode::Esc {
            if self.exo_login.as_ref().is_some_and(Login::replying) {
                if let Some(cancel) = self.validation.as_ref().or(self.cancellation.as_ref()) {
                    cancel.cancel();
                }
                self.queue_paused = !self.queued.is_empty();
                self.close_login();
            } else if let Some(cancel) = &self.validation {
                cancel.cancel();
            } else {
                self.close_login();
            }
            return true;
        }
        if self.discovery_in_progress() {
            return false;
        }
        let Some(login) = self.exo_login.as_mut() else {
            return false;
        };
        match key.code {
            KeyCode::Enter if login.invalid => {}
            KeyCode::Enter
                if login.secret.is_empty() && !matches!(login.action, Action::Register(_)) =>
            {
                login.notice = "Enter an API key first"
            }
            KeyCode::Enter => match std::mem::replace(&mut login.action, Action::Discover) {
                Action::Reply { reply, .. } => {
                    let key = std::mem::take(&mut login.secret);
                    self.exo_login = None;
                    let _ = reply.send(key);
                }
                Action::Register(provider) => {
                    let key = std::mem::take(&mut login.secret);
                    self.exo_login = None;
                    self.check_provider_with_key(provider, (!key.is_empty()).then_some(key));
                }
                Action::Discover => self.start_discovery(None),
            },
            KeyCode::Backspace => {
                login.secret.pop();
            }
            KeyCode::Char('u' | 'U') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                login.secret.clear();
                login.invalid = false;
                login.notice = if matches!(login.action, Action::Register(_)) {
                    OPTIONAL_KEY
                } else {
                    "Enter your API key"
                };
            }
            KeyCode::Char(ch)
                if !key.modifiers.intersects(
                    KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER,
                ) =>
            {
                login.insert(ch.encode_utf8(&mut [0; 4]))
            }
            _ => return false,
        }
        true
    }

    fn restore_unsent(&mut self, prompt: String) {
        if self.input.is_empty() {
            self.input = prompt;
            self.cursor = self.input.len();
        } else {
            self.queued.push_front(prompt);
        }
        self.queue_paused = !self.queued.is_empty();
    }
    fn close_login(&mut self) {
        if let Some(prompt) = self.exo_login.take().and_then(|l| l.pending) {
            self.restore_unsent(prompt);
        }
        self.status = if self.queue_paused {
            "Login cancelled · /queue to review pending messages"
        } else {
            "Connection cancelled"
        }
        .into();
    }

    pub(super) fn finish_discovery(&mut self, result: Option<Discovery>) {
        let cancelled = self.validation.take().is_some_and(|t| t.is_cancelled());
        let Some(result) = result.filter(|_| !cancelled) else {
            self.close_login();
            return;
        };
        let Some(login) = self.exo_login.as_mut() else {
            return;
        };
        match result {
            Err(DiscoveryError::Unauthorized) => {
                login.notice = if login.attempted {
                    "Key rejected · try again"
                } else {
                    "This server requires an API key"
                };
            }
            Err(DiscoveryError::MissingCredential) => login.notice = "API key missing",
            Err(DiscoveryError::Other(error)) => {
                self.close_login();
                self.status.clear();
                self.push_error(format!("ExoLlmAI discovery failed. {error}"));
            }
            Ok(list) => {
                if login.attempt.accept(&list).is_err() {
                    self.close_login();
                    self.status.clear();
                    self.push_error("Could not save the ExoLlmAI connection. Check the private storage path with --storage.".into());
                    return;
                }
                self.use_discovered_models(list);
            }
        }
    }

    fn use_discovered_models(&mut self, list: Vec<Provider>) {
        let pending = self.exo_login.take().and_then(|l| l.pending);
        self.status.clear();
        if let Some(prompt) = pending {
            if providers::find(&self.model).is_some_and(|p| {
                !exollmai::needs_key(&p)
                    && list
                        .iter()
                        .any(|v| v.model == p.model && v.endpoint == p.endpoint)
            }) {
                self.submit(prompt);
            } else {
                self.restore_unsent(prompt);
                self.push_error("Model unavailable. Choose another model with /models.".into());
            }
            return;
        }
        self.open_discovered_models(list);
    }

    pub(super) fn require_login(&mut self, prompt: &str) -> bool {
        if self.model.starts_with("custom/exollmai-")
            && let Some(p) = providers::find(&self.model)
            && exollmai::needs_key(&p)
            && let Some(base) = exollmai::base_url(&p)
        {
            let mut login = Login::new(base.into(), Some(prompt.into()));
            login.key_env = p.key_env;
            self.exo_login = Some(login);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_with_login() -> App {
        let mut app = App::new("Ada".into(), None, None, false, false);
        app.exo_login = Some(Login::new(exollmai::LOCAL.into(), None));
        app
    }
    fn press(app: &mut App, code: KeyCode) {
        app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    #[test]
    fn custom_profiles_use_masked_entry_before_starting_validation() {
        for (protocol, flags, tools) in [
            ("chat", "", false),
            ("anthropic", "key", false),
            ("responses", "tools", true),
            ("exocore", "key tools", true),
        ] {
            let mut app = App::new("Ada".into(), None, None, false, false);
            let history = app.input_history.clone();
            app.submit(format!(
                "/models add team {protocol} https://example.invalid/chat build {flags}"
            ));
            let login = app.exo_login.as_mut().unwrap();
            assert!(login.custom());
            let Action::Register(provider) = &login.action else {
                panic!("expected custom registration")
            };
            assert_eq!(provider.tools, tools);
            assert_eq!(provider.endpoint, "https://example.invalid/chat");
            assert!(provider.key_env.is_none());
            login.insert("test-registration-credential");
            press(&mut app, KeyCode::Esc);
            assert!(app.exo_login.is_none() && app.validation.is_none());
            assert!(app.input.is_empty() && app.history.is_empty());
            assert_eq!(app.input_history, history);
            assert!(!app.status.contains("test-registration-credential"));
            assert!(
                !app.settings
                    .to_string()
                    .contains("test-registration-credential")
            );
        }
    }

    #[test]
    fn invalid_custom_arguments_never_echo_secrets_or_open_a_login() {
        for args in [
            "team chat https://example.invalid/chat build test-registration-credential",
            "team chat https://test-registration-credential@example.invalid/chat build",
            "team chat https://example.invalid/chat?token=test-registration-credential build",
            "team chat https://example.invalid/chat build - test-registration-credential",
        ] {
            let mut app = App::new("Ada".into(), None, None, false, false);
            app.submit(format!("/models add {args}"));
            assert!(app.exo_login.is_none() && app.validation.is_none());
            assert!(
                !app.messages
                    .last()
                    .unwrap()
                    .text
                    .contains("test-registration-credential")
            );
            assert!(app.history.is_empty());
        }
    }

    #[tokio::test]
    async fn custom_key_entry_submit_and_legacy_arguments_start_one_validation() {
        // No yield point here. Cancel each task before the test runtime can poll network I/O.
        for (args, input) in [
            ("", Some("test-registration-credential")),
            ("key", Some("")),
            ("-", None),
            ("EXOFLOW_TEST_ENV tools", None),
        ] {
            let mut app = App::new("Ada".into(), None, None, false, false);
            app.register_model(&format!(
                "team chat https://example.invalid/chat build {args}"
            ));
            if let Some(secret) = input {
                app.exo_login
                    .as_mut()
                    .unwrap()
                    .insert("invalid\nsecond line");
                press(&mut app, KeyCode::Enter);
                assert!(app.validation.is_none());
                app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
                app.exo_login.as_mut().unwrap().insert(secret);
                press(&mut app, KeyCode::Enter);
            }
            assert!(app.exo_login.is_none() && !app.is_loading);
            app.validation
                .take()
                .expect("validation should be active")
                .cancel();
            assert!(app.input.is_empty() && app.history.is_empty());
        }
    }

    #[tokio::test]
    async fn unauthorized_retries_in_the_same_field_and_opens_the_live_catalog() {
        let mut app = app_with_login();
        app.handle_chat_event(ChatEvent::Discovered(Some(Err(
            DiscoveryError::Unauthorized,
        ))));
        assert!(app.exo_login.as_ref().unwrap().notice.contains("requires"));
        press(&mut app, KeyCode::Enter);
        assert!(app.validation.is_none());
        for c in "unused".chars() {
            press(&mut app, KeyCode::Char(c));
        }
        press(&mut app, KeyCode::Backspace);
        assert_eq!(app.exo_login.as_ref().unwrap().masked(), "•••••");
        app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert_eq!(app.exo_login.as_ref().unwrap().masked(), "");
        let login = app.exo_login.as_mut().unwrap();
        login.insert("two\nlines");
        assert!(login.masked().is_empty());
        login.insert(&"x".repeat(4097));
        assert!(login.masked().is_empty());
        login.insert("test-typed-key");
        // The current-thread runtime does not poll the spawned HTTP future.
        // Feed the two discovery responses deterministically.
        press(&mut app, KeyCode::Enter);
        assert!(app.validation.is_some());
        press(&mut app, KeyCode::Char('x'));
        app.finish_discovery(Some(Err(DiscoveryError::Unauthorized)));
        let login = app.exo_login.as_mut().unwrap();
        assert_eq!(login.masked(), "");
        assert!(login.notice.contains("rejected"));
        login.insert("test-typed-replacement");
        press(&mut app, KeyCode::Enter);
        let provider = serde_json::from_value(serde_json::json!({
            "name": "exollmai-test", "endpoint": "https://example.invalid/v1/chat/completions",
            "model":"test-model", "protocol":"chat", "session_auth":true
        }))
        .unwrap();
        // Exercise the selection path without saving a synthetic catalog in a real profile.
        app.validation.take().unwrap().cancel();
        app.use_discovered_models(vec![provider]);
        assert!(app.exo_login.is_none() && app.input.is_empty());
        assert_eq!(app.picker.unwrap().options, ["custom/exollmai-test"]);
        assert!(!app.settings.to_string().contains("test-typed"));
        assert!(!app.input_history.iter().any(|s| s.contains("test-typed")));
    }

    #[test]
    fn cancel_restores_draft_and_transport_errors_do_not_prompt_for_a_key() {
        let mut app = app_with_login();
        let login = app.exo_login.as_mut().unwrap();
        login.pending = Some("reopen my draft".into());
        login.insert("private-fixture");
        app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(app.exo_login.is_none());
        assert_eq!(app.input, "reopen my draft");
        assert!(!app.should_quit && !app.is_loading);
        let mut app = app_with_login();
        app.finish_discovery(Some(Err(DiscoveryError::Other(
            exoflow_sdk::SdkError::new("timeout"),
        ))));
        assert!(app.exo_login.is_none());
        assert!(app.messages.last().unwrap().text.contains("timeout"));
        let mut app = app_with_login();
        app.validation = Some(CancellationToken::new());
        press(&mut app, KeyCode::Esc);
        app.finish_discovery(Some(Err(DiscoveryError::Unauthorized)));
        assert!(app.exo_login.is_none() && app.picker.is_none());
    }

    #[tokio::test]
    async fn key_reply_goes_only_to_the_waiting_request() {
        for validating in [false, true] {
            let mut app = App::new("Ada".into(), None, None, false, false);
            app.input = "draft for later".into();
            let token = CancellationToken::new();
            if validating {
                app.validation = Some(token.clone());
            } else {
                app.is_loading = true;
                app.cancellation = Some(token.clone());
            }
            let (reply, rx) = tokio::sync::oneshot::channel();
            app.handle_chat_event(ChatEvent::ExoLogin(exollmai::LoginRequest {
                base: exollmai::LOCAL.into(),
                custom: validating,
                rejected: true,
                reply,
            }));
            assert!(!app.discovery_in_progress());
            let login = app.exo_login.as_mut().unwrap();
            assert!(login.notice.contains("rejected"));
            assert_eq!(login.custom(), validating);
            login.insert("test-only");
            press(&mut app, KeyCode::Enter);
            assert_eq!(rx.await.unwrap(), "test-only");
            assert_eq!(app.input, "draft for later");
            assert!(app.exo_login.is_none() && !token.is_cancelled());
            assert!(app.history.is_empty());
            let (reply, rx) = tokio::sync::oneshot::channel();
            app.handle_chat_event(ChatEvent::ExoLogin(exollmai::LoginRequest {
                base: exollmai::LOCAL.into(),
                custom: validating,
                rejected: true,
                reply,
            }));
            press(&mut app, KeyCode::Esc);
            assert!(token.is_cancelled());
            assert!(rx.await.is_err());
            assert!(app.exo_login.is_none());
            assert_eq!(app.input, "draft for later");
        }
    }

    #[test]
    fn cancelled_queued_login_keeps_the_draft_and_message_order() {
        let mut app = app_with_login();
        app.input = "unsent draft".into();
        app.queued.push_back("second".into());
        app.exo_login.as_mut().unwrap().pending = Some("first".into());
        press(&mut app, KeyCode::Esc);
        assert!(app.queue_paused);
        assert_eq!(app.queued, ["first", "second"]);
        assert_eq!(app.input, "unsent draft");
        assert!(app.status.contains("/queue"));
    }
}
