//! The main turn and each worker enforce this policy after tool normalization.
//! The SDK separately verifies workspace paths and tool-specific permissions.
use super::*;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Ask,
    ReadOnly,
    Workspace,
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Decision {
    Allow,
    Prompt,
    Deny,
}

impl Mode {
    pub fn from_settings(settings: &Value) -> Self {
        match settings["accessMode"].as_str() {
            Some("workspace") => Self::Workspace,
            Some("read-only") => Self::ReadOnly,
            _ => Self::Ask,
        }
    }

    // Only runtime copies have the mode stamped by App::access_mode. An
    // on-disk value of "full" must never opt the user in on a later run.
    pub(super) fn from_request(settings: &Value) -> Self {
        if settings["accessMode"] == "full" {
            Self::Full
        } else {
            Self::from_settings(settings)
        }
    }

    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Workspace => "workspace",
            Self::Full => "full",
            Self::ReadOnly => "read-only",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ReadOnly => "Read only",
            Self::Workspace => "Workspace",
            Self::Full => "Full access",
            Self::Ask => "Ask",
        }
    }

    pub fn offered(self, name: &str) -> bool {
        self != Self::ReadOnly
            || matches!(
                name,
                "ask_question"
                    | "read"
                    | "search"
                    | "tree"
                    | "glob"
                    | "grep"
                    | "fetch_site"
                    | "webfetch"
                    | "wikipedia"
                    | "memory"
            )
    }

    pub fn decide(self, name: &str, input: &Value, remote: bool, cwd: &Path) -> Decision {
        use Decision::*;
        if remote {
            // The caller resolves only aliases from enabled, mentioned servers.
            return match self {
                Self::ReadOnly => Deny,
                Self::Full => Allow,
                _ => Prompt,
            };
        }
        if !self.offered(name) {
            return Deny;
        }
        match name {
            "read" | "tree" | "glob" | "grep" => Allow,
            // This approves displaying a validated local question only. An answer
            // never substitutes for permission to execute a subsequent action.
            "ask_question" => match exoflow_sdk::questions::Question::parse(input) {
                Ok(_) => Allow,
                Err(_) => Deny,
            },
            "memory"
                if self == Self::ReadOnly
                    && !matches!(input["action"].as_str(), Some("read" | "list")) =>
            {
                Deny
            }
            "create" | "write" | "edit" => {
                let Some(raw) = input["filePath"].as_str() else {
                    return Deny;
                };
                let Ok(path) = exoflow_sdk::tools::workspace_path(cwd, Path::new(raw)) else {
                    return Deny;
                };
                if self == Self::Full {
                    return Allow;
                }
                if self != Self::Workspace || name == "write" {
                    return Prompt;
                }
                // Do not silently modify hidden configuration or replace a whole file.
                let Ok(root) = cwd.canonicalize() else {
                    return Deny;
                };
                let Ok(relative) = path.strip_prefix(root) else {
                    return Deny;
                };
                if relative
                    .components()
                    .any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
                {
                    return Prompt;
                }
                if name == "create" {
                    return Allow;
                }
                let Some(old) = input["oldText"].as_str().filter(|s| !s.is_empty()) else {
                    return Deny;
                };
                let Some(new) = input["newText"].as_str() else {
                    return Deny;
                };
                if new.trim().is_empty()
                    || fs::metadata(path).map_or(true, |m| old.len() as u64 >= m.len())
                {
                    return Prompt;
                }
                Allow
            }
            "cshell" if matches!(input["action"].as_str(), Some("list" | "output")) => Allow,
            "shell" | "cshell" | "search" | "fetch_site" | "webfetch" | "wikipedia" | "memory"
                if self == Self::Full =>
            {
                Allow
            }
            // A future tool needs an explicit policy before opting out of prompts.
            _ => Prompt,
        }
    }
}

impl App {
    pub(super) fn access_mode(&self) -> Mode {
        let saved = Mode::from_settings(&self.settings);
        if self.plan_mode {
            Mode::ReadOnly
        } else if self.full_access {
            Mode::Full
        } else if saved == Mode::ReadOnly {
            Mode::ReadOnly
        } else if self.allow_all_tools_override {
            Mode::Workspace
        } else {
            saved
        }
    }

    pub(super) fn read_only(&self) -> bool {
        self.access_mode() == Mode::ReadOnly
    }

    pub(super) fn access_command(&mut self, argument: &str) {
        if self.is_loading {
            self.push_error("Finish or cancel the active turn before changing access.".into());
            return;
        }
        let mode = match argument.trim().to_ascii_lowercase().as_str() {
            "" => {
                self.open_picker(
                    PickerKind::Access,
                    format!("Access · {}", self.access_mode().label()),
                    [Mode::Ask, Mode::ReadOnly, Mode::Workspace, Mode::Full]
                        .into_iter()
                        .map(|m| m.label().to_owned())
                        .collect(),
                    false,
                );
                return;
            }
            "read" | "readonly" | "read-only" | "read only" => Mode::ReadOnly,
            "full" | "full access" => Mode::Full,
            "workspace" | "on" | "yes" | "allow" | "true" | "1" => Mode::Workspace,
            "ask" | "permission" | "off" | "prompt" | "false" | "0" => Mode::Ask,
            _ => {
                self.push_error(
                    "Use /access ask, /access read-only, /access workspace or /access full.".into(),
                );
                return;
            }
        };
        if mode == Mode::Full && self.native_cards && !self.full_access {
            self.open_picker(
                PickerKind::FullAccessConfirm,
                "Allow dangerous mode?",
                vec!["Cancel".into(), "Allow full access".into()],
                false,
            );
            return;
        }
        self.apply_access(mode);
    }

    pub(super) fn apply_access(&mut self, mode: Mode) {
        self.allow_all_tools_override = false;
        self.full_access = mode == Mode::Full;
        if !self.full_access {
            self.set_setting("accessMode", json!(mode.key()));
        }
        let detail = match mode {
            Mode::ReadOnly => "File changes, memory writes, shell and MCP tools are blocked.",
            Mode::Workspace => {
                "Workspace file creation and targeted edits are allowed. Overwrites, shell, network, memory and MCP still require approval."
            }
            Mode::Ask => "Inspect workspace files directly. Confirm other tools individually.",
            Mode::Full => {
                "This run only. Agents can run commands with your OS account privileges, edit files, access the network, read named folders and use mentioned plugins without approval. Use /access ask to turn it off."
            }
        };
        let note = if self.plan_mode {
            " Plan mode remains read only."
        } else {
            ""
        };
        self.push_info(format!("{} · {detail}{note}", mode.label()));
    }
}

// Escape control characters instead of deleting them so the displayed action
// cannot hide a command behind terminal cursor movement or a second line.
fn visible(text: &str) -> String {
    text.chars().flat_map(|c| c.escape_debug()).collect()
}

pub(super) fn secret_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase().replace(['_', '-'], "");
    key.ends_with("apikey")
        || key.ends_with("token")
        || key.ends_with("password")
        || matches!(
            key.as_str(),
            "authorization"
                | "proxyauthorization"
                | "cookie"
                | "setcookie"
                | "passphrase"
                | "secret"
                | "clientsecret"
                | "privatekey"
        )
}

// Redact common inline HTTP credentials in shell, MCP and URL previews.
pub(super) fn redact(text: &str) -> String {
    let mut output = String::new();
    let mut obscure_next = false;
    for part in text
        .split_inclusive(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|' | '"' | '\''))
    {
        let value = part.trim_end_matches(|c: char| {
            c.is_whitespace() || matches!(c, ';' | '&' | '|' | '"' | '\'')
        });
        let key = value.trim_matches(':');
        let low = value.to_ascii_lowercase();
        if value.is_empty() {
            output.push_str(part);
            continue;
        }
        if obscure_next && !matches!(low.as_str(), "bearer" | "basic") {
            output.push_str("[redacted]");
            obscure_next = false;
        } else if let Some((prefix, _)) = value.split_once('=')
            && secret_key(prefix.rsplit(['?', '&']).next().unwrap_or(prefix))
        {
            output.push_str(prefix);
            output.push('=');
            if value.ends_with('=') {
                obscure_next = true
            } else {
                output.push_str("[redacted]")
            }
        } else if ["sk-", "ghp_", "github_pat_", "sk-ant-"]
            .iter()
            .any(|p| low.starts_with(p))
        {
            output.push_str("[redacted]");
        } else {
            output.push_str(value);
            obscure_next = matches!(low.as_str(), "bearer" | "basic")
                || ((key.starts_with("--") || value.ends_with(':')) && secret_key(key));
        }
        output.push_str(&part[value.len()..]);
    }
    output
}

pub(super) fn redact_fields(input: &mut Value) {
    match input {
        Value::Object(fields) => {
            for (k, v) in fields {
                if secret_key(k) {
                    *v = json!("[redacted]")
                } else {
                    redact_fields(v)
                }
            }
        }
        Value::Array(list) => {
            for v in list {
                redact_fields(v)
            }
        }
        Value::String(s) => *s = redact(s),
        _ => {}
    }
}

pub(super) fn format_permission_request(name: &str, input: &Value) -> String {
    let mut input = input.clone();
    redact_fields(&mut input);
    let (worker, tool) = name
        .split_once(": ")
        .filter(|(prefix, _)| prefix.starts_with("Worker "))
        .unwrap_or(("", name));
    let public = exoflow_sdk::tools::wire_name(tool);
    let title = if worker.is_empty() {
        visible(public)
    } else {
        format!("{}: {}", visible(worker), visible(public))
    };
    if exoflow_sdk::tools::local_name(tool) == "shell" {
        let command = input["command"].as_str().unwrap_or("(missing command)");
        let cwd = input["cwd"].as_str().unwrap_or("current directory");
        format!(
            "Run {} · host access\n$ {}\nWorking directory · {}",
            title,
            visible(command),
            visible(cwd)
        )
    } else {
        let details = serde_json::to_string_pretty(&input).unwrap_or_default();
        let details = details.lines().map(visible).collect::<Vec<_>>().join("\n");
        format!("Use {}\n{}", title, details)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Decision::*;

    #[test]
    fn permission_preview_preserves_suffix_and_masks_credentials() {
        let input = json!({"command":format!("curl -H 'Authorization: Bearer concealed' {}\necho tail\u{1b}[2J","x".repeat(300))});
        let text = format_permission_request("Worker 1: shell", &input);
        assert!(text.contains("Worker 1: shell-exocore"));
        assert!(text.contains("echo tail") && text.contains("[redacted]"));
        assert!(!text.contains("concealed") && !text.contains('\u{1b}'));
        let text = format_permission_request(
            "MCP tool",
            &json!({"headers":{"x-api-key":"concealed"},"value":"abcdefgh"}),
        );
        assert!(!text.contains("concealed") && text.contains("abcdefgh"));
    }

    #[test]
    fn permission_scroll_does_not_grant_and_queued_prompts_cannot_consent() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        let (tx, mut rx) = oneshot::channel();
        app.handle_chat_event(ChatEvent::Permission {
            name: "shell".into(),
            input: json!({"command":"echo hi"}),
            reply: tx,
        });
        app.submit("yes".into());
        assert!(rx.try_recv().is_err());
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(app.permission_scroll, 1);
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!rx.try_recv().unwrap());
    }
    #[test]
    fn persisted_modes_never_auto_approve_sensitive_tools() {
        let cwd = Path::new(".");
        assert_eq!(
            Mode::from_settings(&json!({"alwaysAllowAccess":true})),
            Mode::Ask
        );
        for mode in [Mode::Ask, Mode::ReadOnly, Mode::Workspace] {
            assert_eq!(mode.decide("read", &json!({}), false, cwd), Allow);
            assert_ne!(mode.decide("read", &json!({}), true, cwd), Allow);
            for name in [
                "shell",
                "memory",
                "search",
                "fetch_site",
                "wikipedia",
                "future_tool",
            ] {
                assert_ne!(
                    mode.decide(name, &json!({"action":"write"}), false, cwd),
                    Allow
                );
            }
            assert_eq!(
                mode.decide("create", &json!({"filePath":"../bad"}), false, cwd),
                Deny
            );
            assert_eq!(
                mode.decide("edit", &json!({"filePath":".env"}), false, cwd),
                Deny
            );
        }
        let (name, input) =
            exoflow_sdk::tools::normalize_tool_call("bash", json!({"commandLine":"echo hello"}));
        assert_eq!(Mode::ReadOnly.decide(&name, &input, false, cwd), Deny);
        assert_eq!(Mode::Workspace.decide(&name, &input, false, cwd), Prompt);
    }

    #[test]
    fn native_full_access_requires_separate_confirmation_without_persistence() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        app.native_cards = true;
        app.settings = json!({"accessMode":"workspace"});
        app.access_command("full");
        assert_eq!(app.access_mode(), Mode::Workspace);
        let warning = app.picker.as_ref().unwrap();
        assert_eq!(warning.kind, PickerKind::FullAccessConfirm);
        assert_eq!(warning.options[warning.selected], "Cancel");
        app.handle_picker_select("Cancel".into());
        assert_eq!(app.access_mode(), Mode::Workspace);
        app.access_command("");
        app.handle_picker_select("Full access".into());
        assert_eq!(app.access_mode(), Mode::Workspace);
        app.handle_picker_select("Allow full access".into());
        assert_eq!(app.access_mode(), Mode::Full);
        assert_eq!(app.settings["accessMode"], "workspace");
    }

    #[test]
    fn full_access_is_explicit_temporary_and_suspended_in_plan_mode() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        app.settings = json!({"accessMode":"full", "alwaysAllowAccess":true});
        assert_eq!(app.access_mode(), Mode::Ask);
        app.is_loading = true;
        app.access_command("full");
        assert!(!app.full_access);
        app.is_loading = false;
        app.settings = json!({"accessMode":"workspace"});
        app.access_command("");
        assert_eq!(app.picker.as_ref().unwrap().options[3], "Full access");
        app.handle_picker_select("Full access".into());
        assert_eq!(app.access_mode(), Mode::Full);
        assert_eq!(app.settings["accessMode"], "workspace");
        app.plan_mode = true;
        assert_eq!(app.access_mode(), Mode::ReadOnly);
        app.plan_mode = false;
        assert_eq!(app.access_mode(), Mode::Full);
    }
    #[test]
    fn all_modes_can_display_a_validated_local_question_group() {
        let group = json!({"question":"Choose","questions":[{"question":"How?"}]});
        for mode in [Mode::Ask, Mode::Workspace, Mode::ReadOnly, Mode::Full] {
            assert_eq!(
                mode.decide("ask_question", &group, false, Path::new(".")),
                Allow
            );
            assert_eq!(
                mode.decide(
                    "ask_question",
                    &json!({"questions":[]}),
                    false,
                    Path::new(".")
                ),
                Deny
            );
        }
        assert_eq!(
            Mode::ReadOnly.decide("ask_question", &group, true, Path::new(".")),
            Deny
        );
        assert_eq!(
            Mode::Ask.decide("ask_question", &group, true, Path::new(".")),
            Prompt
        );
    }

    #[test]
    fn full_access_keeps_workspace_protection_and_question_validation() {
        let cwd = Path::new(".");
        let mode = Mode::Full;
        for name in ["shell", "search", "fetch_site", "wikipedia", "memory"] {
            assert_eq!(mode.decide(name, &json!({}), false, cwd), Allow);
        }
        for name in ["create", "write", "edit"] {
            assert_eq!(
                mode.decide(name, &json!({"filePath":"a.rs"}), false, cwd),
                Allow
            );
            for path in ["../escape", ".env", "src/credentials.json", ".git/config"] {
                assert_eq!(
                    mode.decide(name, &json!({"filePath":path}), false, cwd),
                    Deny
                );
            }
        }
        assert_eq!(mode.decide("ask_question", &json!({}), false, cwd), Deny);
        assert_eq!(mode.decide("future_tool", &json!({}), false, cwd), Prompt);
    }

    #[test]
    fn workspace_prompts_before_overwrite_or_deletion() {
        let root = std::env::temp_dir().join(format!("exoflow-access-{}", session::create_id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("file"), "one two").unwrap();
        let decide = |mode: Mode, name: &str, input: Value| mode.decide(name, &input, false, &root);
        assert_eq!(decide(Mode::Ask, "create", json!({"filePath":"a"})), Prompt);
        assert_eq!(
            decide(Mode::Workspace, "create", json!({"filePath":"a"})),
            Allow
        );
        assert_eq!(
            decide(Mode::Workspace, "create", json!({"filePath":".config/a"})),
            Prompt
        );
        assert_eq!(
            decide(Mode::Workspace, "write", json!({"filePath":"file"})),
            Prompt
        );
        for (old, new, expected) in [
            ("one", "1", Allow),
            ("one", "", Prompt),
            ("one two", "replace", Prompt),
        ] {
            assert_eq!(
                decide(
                    Mode::Workspace,
                    "edit",
                    json!({"filePath":"file","oldText":old,"newText":new})
                ),
                expected
            )
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn read_only_overrides_cli_and_background_launch() {
        let mut app = App::new("Ada".into(), None, None, true, false);
        app.settings = json!({"accessMode":"ask"});
        assert_eq!(app.access_mode(), Mode::Workspace);
        for plan in [false, true] {
            app.plan_mode = plan;
            app.settings["accessMode"] = json!(if plan { "workspace" } else { "read-only" });
            assert!(app.read_only());
            app.submit("/cshell start echo test".into());
            assert!(app.picker.is_none());
            assert_eq!(app.jobs.running(), 0);
            app.submit("/verify".into());
            assert!(!app.is_loading);
        }
    }
}
