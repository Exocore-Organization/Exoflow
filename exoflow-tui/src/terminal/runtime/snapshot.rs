//! A bounded projection of the TUI's existing state. Never serialize App,
//! raw provider responses, credential fields, composer drafts or settings.
use super::*;
use exoflow_sdk::{tools::workspace_path, usage::json_bytes};
use std::{io::Read, path::Path};

fn boundary(text: &str, limit: usize) -> usize {
    let mut end = limit.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    end
}

fn clean(text: &str, limit: usize) -> String {
    let end = boundary(text, limit);
    let mut out = render::details::sanitize(&text[..end]);
    if end != text.len() || out.len() > limit {
        out.truncate(boundary(&out, limit));
        out.push('…');
    }
    out
}

// Stop at the wire budget, including JSON escaping. Never slice a JSON packet
// or drop arbitrary bytes from a tool result stored by the engine.
fn bounded<T: serde::Serialize>(iter: impl Iterator<Item = T>, mut budget: u64) -> Vec<T> {
    iter.take_while(|item| {
        let Some(left) = budget.checked_sub(json_bytes(item) + 1) else {
            return false;
        };
        budget = left;
        true
    })
    .collect()
}

pub(super) fn login_kind(a: &App) -> Option<&'static str> {
    if a.pending_permission.is_some() {
        return None;
    }
    if a.exo_login.is_some() {
        return (!a.discovery_in_progress()).then_some("provider");
    }
    if a.picker.is_some() {
        return None;
    }
    if a.shell_focus && a.shell_input.is_some() {
        return Some("shell");
    }
    match &a.mcp_prompt {
        Some(McpPrompt::ServerName) => Some("mcp_name"),
        Some(McpPrompt::ServerConfig { .. }) => Some("mcp_config"),
        None => None,
    }
}

fn login(a: &App, id: u64) -> Option<Value> {
    let kind = login_kind(a)?;
    let (title, secret) = match kind {
        "provider" => {
            let form = a.exo_login.as_ref()?;
            // Show the destination without endpoint paths, credentials or queries.
            let host = reqwest::Url::parse(&form.base)
                .ok()
                .map(|url| url.origin().ascii_serialization())
                .unwrap_or_else(|| "Provider".to_owned());
            (format!("{} · {}", clean(&host, 320), form.notice), true)
        }
        "shell" => ("Terminal input".to_owned(), a.shell_sensitive),
        "mcp_name" => ("MCP server name".to_owned(), false),
        _ => ("MCP server configuration".to_owned(), true),
    };
    Some(json!({"id":id,"kind":kind,"title":title,"secret":secret}))
}

fn picker_label(a: &App, p: &Picker, n: usize, value: &str) -> String {
    if p.kind.model_list()
        && let Some(model) = a.model_rows.iter().find(|row| row.id == value)
    {
        return clean(&model.label, 512);
    }
    let text = if p.kind == PickerKind::Commands {
        p.display(value)
    } else {
        clean(value, 2048)
    };
    if p.kind == PickerKind::Question
        && a.question.as_ref().and_then(|q| q.recommended.as_deref()) == Some(value)
    {
        return format!("{text} · Recommended");
    }
    if p.kind == PickerKind::Access {
        return format!(
            "{text} · {}",
            match n {
                1 => "Inspect files only",
                2 => "Ask before sensitive operations",
                3 => "No tool prompts for this run, including shell and file edits",
                _ => "Ask before changes and commands",
            }
        );
    }
    text
}

fn picker(a: &App, id: u64) -> Option<Value> {
    let p = a.picker.as_ref()?;
    let question = (p.kind == PickerKind::Question)
        .then_some(a.question.as_ref())
        .flatten();
    let search = p.kind.model_search()
        || p.kind == PickerKind::Commands
        || plugins::tab(p.kind).is_some()
        || question.is_some_and(|q| !q.confirmation);
    let detail = if let Some(q) = question {
        clean(&format!("{}\n{}", q.question, q.description), 2048)
    } else if p.kind == PickerKind::JobStart {
        a.messages
            .iter()
            .rev()
            .find(|m| m.role == MessageRole::Info && m.text.starts_with("Run in "))
            .map(|m| clean(&m.text, 8192))
            .unwrap_or_default()
    } else if p.kind == PickerKind::Status
        && let Some(panel) = &a.status_panel
    {
        let theme = crate::ui::theme::resolve(&a.theme_name, &a.settings);
        let rows = panel.rows(a, p.selected, 48, theme);
        clean(
            &rows
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
            16384,
        )
    } else {
        String::new()
    };
    // Keep original indices. Applying a filter here would turn a tap into
    // selecting a different host action.
    let labels = p
        .options
        .iter()
        .enumerate()
        .take(1024)
        .map(|(i, value)| picker_label(a, p, i, value));
    let items = bounded(labels, 192 * 1024);
    Some(json!({
        "id":id, "title":clean(&p.title, 2048), "kind":format!("{:?}", p.kind),
        "selected":p.selected, "count":p.options.len(), "items":items,
        "multi":p.multi_select, "checked":a.multi_selected,
        "detail":detail, "searchable":search,
        "query":if search {clean(&p.query, 1024)} else {String::new()},
    }))
}

fn invocation(call: &activity::Call, prefs: activity::Prefs) -> Value {
    let m = &call.message;
    json!({
        "id":m.id,
        "title":clean(&call.title(prefs, 140), 512),
        "text":clean(&m.text, 16384),
        "running":call.running,
        "failed":m.role==MessageRole::Error,
        "path":clean(m.tool_path.as_deref().unwrap_or_default(), 512),
        "command":clean(m.tool_command.as_deref().unwrap_or_default(), 2048),
        "language":clean(m.tool_language.as_deref().unwrap_or_default(), 64),
    })
}

pub(in crate::terminal) fn permission_preview(name: &str, mut input: Value) -> Value {
    access::redact_fields(&mut input);
    let get = |fields: &[&str]| fields.iter().find_map(|&k| input[k].as_str()).unwrap_or("");
    let path = get(&["filePath", "file_path", "path", "target", "cwd", "url"]);
    let action = match exoflow_sdk::tools::local_name(name) {
        "create" => "Create file",
        "write" => "Write file",
        "edit" => "Edit file",
        "patch" | "apply_patch" => "Apply patch",
        "shell" => "Run command",
        "read" => "Read file",
        "cshell" => "Manage process",
        "memory" => "Update memory",
        _ => name,
    };
    let mut fields = Vec::new();
    if let Some(obj) = input.as_object() {
        for (key, val) in obj.iter().take(32) {
            let v = match val.as_str() {
                Some(v) => clean(v, 12288),
                None => clean(&val.to_string(), 2048),
            };
            fields.push(json!({"label":clean(key,72),"value":v}));
        }
    }
    json!({"title":clean(action,220),"tool":clean(name,180),"target":clean(path,1024),
        "fields":bounded(fields.into_iter(),32768)})
}

fn transcript(a: &App) -> Vec<Value> {
    let prefs = activity::Prefs::read(&a.settings);
    let latest = a
        .messages
        .iter()
        .rev()
        .take(MAX_VISIBLE_MESSAGES)
        .map(|msg| {
            if let Some(phase) = &msg.phase {
                let running = phase.elapsed.is_none() && a.is_loading;
                json!({"id":msg.id, "role":"thinking", "running":running,
                    "title":clean(&msg.label, 180), "text":clean(&msg.text, 4096),
                    "signaled":phase.signaled, "outcome":if !running && phase.elapsed.is_none() { "Interrupted" } else { phase.outcome },
                    "ms":phase.elapsed.or_else(|| running.then(|| phase.start.elapsed())).map(|d|d.as_millis() as u64)})
            } else if let Some(report) = a.compactions.get(&msg.id) {
                json!({
                    "id":msg.id, "role":"compact", "text":clean(&report.notes, 65536),
                    "previous":report.previous, "current":report.current, "estimated":true,
                    "automatic":report.automatic, "local":report.local,
                    "checkpoint":clean(&report.checkpoint, 128)
                })
            } else if let Some(group) = a
                .activity
                .groups
                .get(&msg.id)
                .filter(|g| !g.calls.is_empty())
            {
                let selected = group
                    .calls
                    .iter()
                    .rev()
                    .take(128)
                    .map(|call| invocation(call, prefs));
                let mut calls = bounded(selected, 192 * 1024);
                calls.reverse();
                json!({
                    "id":msg.id, "role":"tool", "title":clean(&group.title(prefs,140),512),
                    "text":"", "calls":calls,"count":group.calls.len(),"failed":group.failed,
                    "running":!group.running.is_empty()
                })
            } else {
                let role = match msg.role {
                    MessageRole::User => "user",
                    MessageRole::Assistant => "assistant",
                    MessageRole::Tool => "tool",
                    MessageRole::Error => "error",
                    MessageRole::Info => "info",
                };
                json!({"id": msg.id, "role":role, "title":clean(&msg.label, 512),
                   "text":clean(&msg.text, 65536)})
            }
        });
    let mut rows = bounded(latest, 768 * 1024);
    rows.reverse();
    let mut note = false;
    for row in &mut rows {
        if row["role"] == "user" {
            note = row["text"]
                .as_str()
                .is_some_and(super::super::native_cards::notes);
        } else if note && row["role"] == "assistant" {
            row["notebook"] = json!(true);
        }
    }
    rows
}

fn components_safe(path: &Path) -> bool {
    path.iter().all(|part| {
        let Some(name) = part.to_str() else {
            return false;
        };
        let name = name.to_ascii_lowercase();
        !name.starts_with('.')
            && !name.contains(']')
            && !name.chars().any(char::is_control)
            && !matches!(
                name.as_str(),
                "node_modules"
                    | "target"
                    | "build"
                    | "key.properties"
                    | "secrets.json"
                    | "credentials"
                    | "auth.json"
                    | "id_dsa"
                    | "id_ecdsa"
            )
            && ![".p12", ".jks", ".kdbx", ".pfx", ".keystore"]
                .iter()
                .any(|suffix| name.ends_with(suffix))
    })
}

pub(super) fn checked_path(root: &Path, path: &Path) -> Result<PathBuf, String> {
    let bad = || "Choose a regular file or folder inside this workspace.".to_owned();
    let path = workspace_path(root, path).map_err(|_| bad())?;
    let relative = path.strip_prefix(root).map_err(|_| bad())?;
    if !components_safe(relative) {
        return Err(bad());
    }
    Ok(path)
}

pub(super) fn read_attachment(cwd: &Path, path: &Path) -> Result<String, String> {
    let root = cwd.canonicalize().map_err(|_| "Workspace unavailable.")?;
    let file = checked_path(&root, path)?;
    let name = file
        .strip_prefix(&root)
        .ok()
        .and_then(Path::to_str)
        .ok_or("Invalid attachment name.")?;
    let mut open = fs::OpenOptions::new();
    open.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK);
    }
    let handle = open
        .open(&file)
        .map_err(|_| "Cannot open this attachment.")?;
    if !handle.metadata().is_ok_and(|m| m.is_file())
        || file.canonicalize().ok().as_ref() != Some(&file)
    {
        return Err("Select a regular workspace file.".into());
    }
    let mut bytes = Vec::new();
    handle
        .take(30_001)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read attachment.")?;
    let excerpt = bytes.len() > 30_000;
    bytes.truncate(30_000);
    if excerpt
        && let Err(e) = std::str::from_utf8(&bytes)
        && e.error_len().is_none()
    {
        bytes.truncate(e.valid_up_to());
    }
    let text = std::str::from_utf8(&bytes)
        .ok()
        .filter(|text| !text.contains('\0'))
        .ok_or("Choose a UTF-8 text or code file.")?;
    let end = if excerpt {
        "\n[File excerpt limited to 30,000 bytes.]"
    } else {
        ""
    };
    Ok(format!("[Attached file: {name}]\n{text}{end}"))
}

#[derive(Default)]
struct Listing {
    key: PathBuf,
    stamp: Option<std::time::SystemTime>,
    rows: Vec<Value>,
}

impl Listing {
    fn get(&mut self, key: &Path, load: impl FnOnce() -> Vec<Value>) -> Vec<Value> {
        let modified = key.symlink_metadata().ok().and_then(|m| m.modified().ok());
        if self.key != key || self.stamp != modified {
            self.rows = load();
            self.key = key.to_owned();
            self.stamp = modified;
        }
        self.rows.clone()
    }
}

// One active workspace and one session catalogue per runtime thread. The TUI
// writes sessions with an atomic rename, which changes the directory stamp.
// Each entry retains display metadata only, never session contents.
thread_local! {
    static SESSIONS: std::cell::RefCell<Listing> = std::cell::RefCell::default();
    static FILES: std::cell::RefCell<Listing> = std::cell::RefCell::default();
}

pub(super) fn invalidate_sessions() {
    SESSIONS.with_borrow_mut(|cache| *cache = Listing::default());
}

fn sessions() -> Vec<Value> {
    let dir = session::data_dir().join("sessions");
    SESSIONS.with_borrow_mut(|cache| {
        cache.get(&dir, || {
            session::catalogue().into_iter().map(|items| {
                Value::Array(bounded(
                    items.into_iter().filter(|s| session::valid_id(&s.id))
                        .map(|s| json!({"id":s.id, "title":clean(&s.title,512), "updated":s.updated_at})),
                    64 * 1024,
                ))
            }).collect()
        })
    })
}

pub(super) fn invalidate_files() {
    FILES.with_borrow_mut(|cache| *cache = Listing::default());
}

pub(super) fn files(cwd: &Path, requested: &Path) -> (String, Vec<Value>) {
    let Ok(root) = cwd.canonicalize() else {
        return Default::default();
    };
    let Ok(dir) = checked_path(&root, requested) else {
        return Default::default();
    };
    if !dir.is_dir() {
        return Default::default();
    }
    let name = dir
        .strip_prefix(&root)
        .unwrap_or_else(|_| Path::new(""))
        .to_string_lossy()
        .into_owned();
    let rows = FILES.with_borrow_mut(|cache| {
        cache.get(&dir, || {
            let mut entries: Vec<_> = ignore::WalkBuilder::new(&dir)
                .max_depth(Some(1))
                .follow_links(false)
                .hidden(true)
                .require_git(false)
                .build()
                .skip(1)
                .take(1024)
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    let kind = entry.file_type()?;
                    if !kind.is_file() && !kind.is_dir() {
                        return None;
                    }
                    let path = checked_path(&root, entry.path()).ok()?;
                    let name = path.strip_prefix(&root).ok()?.to_str()?;
                    let stamp = kind
                        .is_file()
                        .then(|| super::remove::stamp(&path))
                        .flatten();
                    Some((!kind.is_dir(), name.to_owned(), stamp))
                })
                .collect();
            entries.sort_unstable();
            bounded(
                entries
                    .into_iter()
                    .map(|(file, path, stamp)| json!({"path":path,"dir":!file,"stamp":stamp})),
                128 * 1024,
            )
        })
    });
    (name, rows)
}

fn models() -> Vec<Value> {
    let local = exoflow_sdk::get_exocore_models()
        .into_iter()
        .map(|id| json!({"id":id,"label":clean(render::display_model(&id),512)}));
    let installed = exoflow_sdk::providers::installed()
        .into_iter()
        .map(|p| json!({"id":p.id(),"label":clean(p.label(),512)}));
    bounded(local.chain(installed), 96 * 1024)
}

pub(super) fn build(a: &App, dialog_id: u64, directory: &Path) -> Value {
    let (folder, entries) = files(&a.cwd, directory);
    let title = a
        .session_title
        .as_deref()
        .or_else(|| {
            a.messages
                .iter()
                .find(|m| m.role == MessageRole::User)
                .map(|m| m.text.as_str())
        })
        .unwrap_or("New chat");
    let mut state = json!({
        "version":1, "session":a.session_id,
        "username":if a.screen==Screen::OnboardingUsername {""} else {a.username.as_str()},
        "workspace":a.cwd.to_string_lossy(), "folder":folder,
        "model":a.model, "modelLabel":clean(a.active_model_label(),512),
        "title":clean(title,240), "status":clean(&a.status,2048),
        "running":a.is_loading, "paused":a.paused(), "plan":a.plan_mode,
        "access":a.access_mode().label(), "queued":a.queued.len(),
        "effort":a.effort_snapshot(), "thinking":a.thinking,
        "context":a.context_percent.min(100), "tokens":a.usage.total,
        "mobileUi":crate::migration::preferences(&a.settings["mobileUi"].to_string()).unwrap_or_else(|_|json!({})),
        "reducedMotion":a.settings["reducedMotion"]==true,
        "tasks": bounded(a.tasks.rows().iter().map(|row|clean(row,1024)), 32768),
        "workers":bounded(a.workers.iter().map(|w|clean(&w.row(),1024)), 32768),
        "permission":a.pending_permission.as_ref().map(|request|
            json!({"id":dialog_id,"text":clean(request,16384),"preview":a.permission_preview})),
        "commands":COMMANDS.iter().map(|cmd|cmd.name).collect::<Vec<_>>(),
        "stream":clean(&a.streaming,65536),
        "login":login(a,dialog_id),
    });
    if a.pending_permission.is_none() && a.exo_login.is_none() {
        state["picker"] = picker(a, dialog_id).unwrap_or(Value::Null);
    } else {
        state["picker"] = Value::Null;
    }
    state["models"] = Value::Array(models());
    state["files"] = Value::Array(entries);
    // The client only needs mention names, never MCP connection details.
    state["mcpNames"] = json!(
        a.settings["mcpServers"]
            .as_object()
            .into_iter()
            .flat_map(|servers| servers.keys())
            .filter(|name| plugins::valid_name(name)
                && !name.ends_with('.')
                && plugins::Item::Server((*name).clone()).enabled(&a.settings) == Some(true))
            .take(256)
            .collect::<Vec<_>>()
    );
    let mut chats = sessions().into_iter();
    state["sessions"] = chats.next().unwrap_or_else(|| json!([]));
    state["archivedSessions"] = chats.next().unwrap_or_else(|| json!([]));
    state["messages"] = Value::Array(transcript(a));
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thinking_steps_are_display_only() {
        use crate::terminal::ChatEvent;
        let mut a = App::new("Test".into(), None, None, false, false);
        a.is_loading = true;
        let before = a.history.clone();
        a.handle_chat_event(ChatEvent::ModelStart(std::time::Instant::now()));
        assert_eq!(transcript(&a).last().unwrap()["running"], true);
        a.handle_chat_event(ChatEvent::ModelEnd {
            elapsed: std::time::Duration::from_millis(1250),
            signaled: true,
            summary: "Checked the clock.".into(),
            outcome: "Response received",
        });
        let rows = transcript(&a);
        let row = rows.last().unwrap();
        assert_eq!(row["role"], "thinking");
        assert_eq!(row["text"], "Checked the clock.");
        assert_eq!(row["ms"], 1250);
        assert_eq!(row["running"], false);
        assert_eq!(a.history, before);
    }

    #[test]
    fn attachment_stays_inside_workspace_and_supports_utf8_excerpts() {
        let root = std::env::temp_dir().join(format!("exo-snapshot-{}", session::create_id()));
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        fs::create_dir(root.join("src")).unwrap();
        fs::create_dir(root.join(".private")).unwrap();
        fs::write(root.join("src/example.rs"), "🐾".repeat(7600)).unwrap();
        fs::write(root.join("keys.pem"), "credential").unwrap();
        fs::write(root.join(".private/user.rs"), "private").unwrap();
        fs::write(root.join("binary"), [0, 1, 2]).unwrap();
        let body = read_attachment(&root, Path::new("src/example.rs")).unwrap();
        assert!(body.starts_with("[Attached file: src/example.rs]\n"));
        assert!(body.ends_with("[File excerpt limited to 30,000 bytes.]"));
        for path in ["../other", "keys.pem", ".private/user.rs", "binary", "src"] {
            assert!(read_attachment(&root, Path::new(path)).is_err());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("src/example.rs"), root.join("link")).unwrap();
            assert!(read_attachment(&root, Path::new("link")).is_err());
        }
        let (folder, rows) = files(&root, Path::new("src"));
        assert_eq!(folder, "src");
        assert_eq!(
            rows,
            vec![
                json!({"path":"src/example.rs","dir":false,"stamp":super::super::remove::stamp(&root.join("src/example.rs"))})
            ]
        );
        assert!(files(&root, Path::new(".private")).1.is_empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn compaction_is_a_single_card_across_turns_and_session_restore() {
        let summary = "OBJECTIVE\nship\nUSER REQUIREMENTS\nnone\nCURRENT STATE\nready\nCOMPLETED\nbuild\nDECISIONS\nnone\nFILES\nnone\nPENDING WORK\ntest\nNEXT MOVE\nverify\nBLOCKERS\nnone\nTEST STATUS\npending\nIMPORTANT CONSTRAINTS\nnone\nSUBAGENTS\nnone";
        let mut app = App::new("Test".into(), None, None, false, false);
        let mut report: context::Report = serde_json::from_value(json!({
            "previous":5000, "current":700, "count":7, "automatic":false,
            "checkpoint":"abc", "local":false, "position":1
        }))
        .unwrap();
        report.notes = summary.into();
        app.handle_chat_event(ChatEvent::Compacted(report));
        app.push_message(DisplayMessage::new(
            MessageRole::User,
            String::new(),
            "Continue".into(),
        ));
        let live = transcript(&app);
        assert_eq!(live.len(), 2);
        let mut saved = session::session_from(
            "sample".into(),
            &app.model,
            &app.cwd,
            vec![
                json!({"role":"assistant","content":format!("[Conversation checkpoint]\n{summary}")}),
                json!({"role":"user","content":"Continue"}),
            ],
        );
        saved.compaction = app.latest_compaction();
        let encoded = serde_json::to_string(&saved).unwrap();
        assert_eq!(encoded.matches("OBJECTIVE").count(), 1);
        let loaded: session::Session = serde_json::from_str(&encoded).unwrap();
        let mut restored = App::new("Test".into(), None, None, false, false);
        restored.history = loaded.messages;
        restored.restore_transcript(loaded.compaction);
        for rows in [live, transcript(&restored)] {
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0]["role"], "compact");
            assert!(rows[0]["id"].is_u64());
            assert_eq!(rows[0]["previous"], 5000);
            assert_eq!(rows[0]["current"], 700);
            assert_eq!(rows[0]["estimated"], true);
            assert_eq!(rows[0]["automatic"], false);
            assert_eq!(rows[0]["checkpoint"], "abc");
            assert_eq!(rows[0]["text"], summary);
            assert_eq!(rows[1]["role"], "user");
        }
    }

    #[test]
    fn projection_excludes_drafts_login_keys_and_nonvisual_settings() {
        let mut app = App::new("Test".into(), None, None, false, false);
        app.input = "must-not-leak".into();
        app.settings["mobileUi"] = json!({"themeChoice":"light","token":"must-not-leak"});
        let mut form =
            exo_login::Login::new("https://example.org/secret?key=must-not-leak".into(), None);
        form.insert("must-not-leak");
        app.exo_login = Some(form);
        app.streaming = "hello \x1b[31msk-secret-redact\x1b[0m".into();
        let state = build(&app, 22, Path::new(""));
        assert_eq!(state["login"]["id"], 22);
        assert_eq!(state["login"]["secret"], true);
        assert_eq!(state["mobileUi"], json!({"themeChoice":"light"}));
        assert!(!state.to_string().contains("must-not-leak"));
        assert!(!state["stream"].as_str().unwrap().contains("secret-redact"));
    }

    #[test]
    fn group_projection_is_bounded_and_preserves_order_and_failures() {
        let mut app = App::new("Test".into(), None, None, false, false);
        app.settings = json!({});
        for id in 1..=40 {
            let mut msg =
                DisplayMessage::new(MessageRole::Tool, "read-exocore".into(), "x".repeat(20000));
            msg.tool_path = Some(format!("file{id}"));
            if id == 40 {
                msg.role = MessageRole::Error
            }
            app.add_call(id, msg, false);
        }
        let rows = transcript(&app);
        let group = rows.last().unwrap();
        assert_eq!(group["count"], 40);
        assert_eq!(group["failed"], 1);
        assert!(json_bytes(&rows) < 768 * 1024);
        let calls = group["calls"].as_array().unwrap();
        assert!(calls.len() < 40);
        assert_eq!(calls.last().unwrap()["failed"], true);
        assert!(
            calls
                .windows(2)
                .all(|slice| slice[0]["id"].as_u64() < slice[1]["id"].as_u64())
        );
        assert_eq!(
            app.activity.groups[&app.messages.last().unwrap().id]
                .calls
                .len(),
            40
        );
    }
}
