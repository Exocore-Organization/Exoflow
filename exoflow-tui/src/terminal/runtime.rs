//! Local, authenticated GUI endpoint. Owns the same App and turn reducer as
//! interactive mode, without opening a PTY or rendering terminal frames.
use super::*;
use exoflow_link::{ADDR, Channel, MAX_REQUEST, MAX_STATE, Secret};
use std::net::TcpStream;
mod chess;
mod remove;
mod snapshot;
pub(super) use snapshot::permission_preview;

struct Request {
    data: Value,
    reply: oneshot::Sender<Vec<u8>>,
}
fn connection(
    socket: TcpStream,
    secret: &Secret,
    requests: mpsc::Sender<Request>,
) -> io::Result<()> {
    let mut channel = Channel::accept(socket, secret)?;
    loop {
        let data = channel.receive(MAX_REQUEST)?;
        let (reply, rx) = oneshot::channel();
        if requests.blocking_send(Request { data, reply }).is_err() {
            break;
        }
        let Ok(bytes) = rx.blocking_recv() else { break };
        channel.send(&bytes)?;
    }
    Ok(())
}

struct Driver {
    app: App,
    folder: PathBuf,
    trash: Option<remove::Removed>,
    chess: chess::Opponent,
    revision: u64,
    dialog: u64,
    last_refresh: Instant,
}
impl Driver {
    fn init() -> io::Result<Self> {
        exoflow_sdk::config::migrate_legacy_config_dir()?;
        session::migrate_sessions_to_data_dir();
        let saved = settings::load();
        let id = saved["nativeSession"]
            .as_str()
            .filter(|s| session::valid_id(s) && session::load(s).is_some_and(|item| !item.archived))
            .map(str::to_owned);
        let mut app = App::new(load_username(), None, id, false, false);
        app.native_cards = true;
        app.thinking = Some(true);
        if app.username.is_empty() {
            app.screen = Screen::OnboardingUsername
        }
        app.init_plugins();
        let mut random = [0; 8];
        getrandom::fill(&mut random).map_err(|_| io::Error::other("No entropy"))?;
        let seed = u64::from_le_bytes(random) >> 12;
        Ok(Self {
            app,
            folder: PathBuf::from("."),
            trash: None,
            chess: chess::Opponent::default(),
            revision: seed,
            dialog: seed,
            last_refresh: Instant::now(),
        })
    }
    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
    fn modal(&self) -> bool {
        self.app.pending_permission.is_some()
            || self.app.picker.is_some()
            || snapshot::login_kind(&self.app).is_some()
    }
    fn remember(&self) {
        let a = &self.app;
        if a.state_reset || a.session_save_failed || a.history.is_empty() {
            return;
        }
        let mut config = settings::load();
        if config["nativeSession"] != a.session_id {
            config["nativeSession"] = json!(a.session_id);
            if let Err(e) = settings::save(&config) {
                eprintln!("Cannot save active session: {e}")
            }
        }
    }
    fn history(&mut self, msg: &Value) -> Result<(), String> {
        if self.modal() {
            return Err("Finish the open dialog first.".into());
        }
        let a = &mut self.app;
        if a.is_loading || !a.queued.is_empty() || a.side.active() || a.jobs.running() > 0 {
            return Err("Finish pending work before changing saved chats.".into());
        }
        let ids = msg["ids"]
            .as_array()
            .filter(|v| (1..=32).contains(&v.len()))
            .ok_or("Select 1 to 32 conversations.")?;
        let title = msg["text"].as_str().unwrap_or_default().trim();
        let action = msg["action"].as_str().unwrap_or_default();
        match action {
            "rename"
                if ids.len() == 1
                    && !title.is_empty()
                    && title.chars().count() <= 120
                    && !title.chars().any(char::is_control) => {}
            "archive" | "restore" => {}
            "delete" if msg["confirmed"] == true => {}
            _ => return Err("Invalid or unconfirmed chat action.".into()),
        }
        let mut targets = std::collections::BTreeSet::new();
        for value in ids {
            let id = value
                .as_str()
                .filter(|id| session::valid_id(id))
                .ok_or("Invalid chat ID.")?;
            if !targets.insert(id) {
                return Err("Duplicate chat ID.".into());
            }
        }
        let active = targets.contains(a.session_id.as_str());
        let detach = active && matches!(action, "delete" | "archive");
        // Lock every target before changing any of them. The active session
        // needs its own save lock inside new_chat, so lock it after detaching.
        let mut locks = Vec::new();
        for &id in &targets {
            if !(detach && id == a.session_id) {
                locks.push(a.shared.write_guard(id)?);
            }
            session::check_history_item(id)?;
        }
        if detach {
            let old = a.session_id.clone();
            a.new_chat();
            if a.session_id == old {
                return Err("Could not save and close the active conversation.".into());
            }
            locks.push(a.shared.write_guard(&old)?);
        }
        snapshot::invalidate_sessions();
        for id in targets {
            session::change_history(id, action, title)?;
            if id == a.session_id {
                if action == "rename" {
                    a.session_title = Some(title.to_owned());
                }
                a.shared.observe(id);
            }
        }
        Ok(())
    }
    fn apply(&mut self, msg: &Value) -> Result<(), String> {
        let op = msg["op"].as_str().unwrap_or_default();
        let text = msg["text"].as_str().unwrap_or("");
        let id = msg["id"].as_str().unwrap_or("");
        if op == "stop" {
            self.app.should_quit = true;
            return Ok(());
        }
        if self.modal()
            && !matches!(op, "cancel" | "pause" | "resume")
            && msg["id"].as_u64() != Some(self.dialog)
        {
            return Err("The active dialog changed. Review it again.".into());
        }
        let a = &mut self.app;
        if a.screen == Screen::OnboardingUsername {
            if op != "username"
                || text.trim().is_empty()
                || text.len() > 256
                || text.chars().any(char::is_control)
            {
                return Err("Enter a valid username first.".into());
            }
            a.input = text.into();
            a.handle_onboarding_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
            return Ok(());
        }
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        if a.pending_permission.is_some() && !matches!(op, "permission" | "cancel" | "close") {
            return Err("Respond to the permission request first.".into());
        }
        match op {
            "prompt" | "edit_prompt" => {
                if text.len() > 65536 || text.contains('\0') {
                    return Err("Invalid prompt or over 64 KiB.".into());
                }
                if a.plugin_health.required() {
                    return Err("Waiting for required plugins.".into());
                }
                let mut prompt = text.trim().to_owned();
                if let Some(files) = msg["files"].as_array() {
                    if files.len() > 16 {
                        return Err("Select at most 16 files.".into());
                    }
                    for file in files {
                        let path = file.as_str().ok_or("Choose a workspace file.")?;
                        prompt.push_str("\n\n");
                        prompt.push_str(&snapshot::read_attachment(
                            &a.cwd,
                            std::path::Path::new(path),
                        )?);
                        if prompt.len() > 65536 {
                            return Err("Prompt and files exceed 64 KiB.".into());
                        }
                    }
                }
                if prompt.trim().is_empty() {
                    return Err("Enter a prompt.".into());
                }
                if op == "edit_prompt" {
                    if msg["session"] != a.session_id {
                        return Err("Conversation changed. Review the message again.".into());
                    }
                    let id = msg["message"].as_u64().ok_or("Select a message.")?;
                    a.edit_turn(id, prompt)?;
                } else {
                    a.submit(prompt);
                }
            }
            "new" => a.new_chat(),
            "trash_file" | "undo_trash" => return self.change_file(msg),
            "history" => return self.history(msg),
            "mode" => a.change_mode(if msg["plan"] == true { "plan" } else { "agent" }),
            "model" => a.select_model(id.into()),
            "session" if session::valid_id(id) => {
                if session::load(id).is_none_or(|saved| saved.archived) {
                    return Err("Restore this chat or choose another saved conversation.".into());
                }
                a.load_selected_session(id);
                self.folder = ".".into();
            }
            "pause" | "resume" => a.pause(op == "pause"),
            "cancel" => {
                if let Some(cancel) = &a.cancellation {
                    cancel.cancel()
                }
                if let Some(cancel) = a.validation.take() {
                    cancel.cancel()
                }
                if a.pending_permission.is_some() {
                    a.resolve_permission(false)
                }
                a.pending_question_reply.take();
                a.dismiss_request_login();
            }
            "permission" if a.pending_permission.is_some() => {
                a.resolve_permission(msg["allow"].as_bool().ok_or("Choose Allow or Deny.")?)
            }
            "close" => {
                if a.mcp_prompt.take().is_none() {
                    a.handle_key(key(KeyCode::Esc));
                }
            }
            "login" => match snapshot::login_kind(a) {
                Some("provider") => {
                    if let Some(form) = a.exo_login.as_mut() {
                        form.insert(text)
                    }
                    a.handle_login_key(key(KeyCode::Enter), false);
                }
                Some("mcp_name" | "mcp_config") => a.handle_mcp_prompt(text.to_owned()),
                Some("shell") => a
                    .shell_input
                    .as_ref()
                    .ok_or("Terminal closed.")?
                    .try_send(format!("{text}\n"))
                    .map_err(|_| "Terminal input unavailable.")?,
                _ => return Err("No input requested.".into()),
            },
            "pick" | "key" | "answer" | "filter" if a.picker.is_some() => {
                let mut p = a.picker.take().unwrap();
                let action = match op {
                    "pick" => {
                        let index = msg["index"].as_u64().unwrap_or(u64::MAX) as usize;
                        if index >= p.options.len() {
                            a.picker = Some(p);
                            return Err("Selection unavailable.".into());
                        }
                        p.selected = index;
                        Some(if msg["toggle"] == true {
                            KeyCode::Char(' ')
                        } else {
                            KeyCode::Enter
                        })
                    }
                    "filter" | "answer" => {
                        let query: String = text
                            .chars()
                            .filter(|c| !c.is_control())
                            .take(1024)
                            .collect();
                        p.query.clear();
                        if p.kind.model_search() {
                            a.search_models(&mut p, &query)
                        } else {
                            p.query = query;
                            if p.kind == PickerKind::Commands {
                                p.filter_commands()
                            }
                            if plugins::tab(p.kind).is_some() {
                                a.plugin_browser.filter(&mut p, &a.settings)
                            }
                        }
                        (op == "answer").then_some(KeyCode::Enter)
                    }
                    _ => match msg["key"].as_str().unwrap_or_default() {
                        "left" => Some(KeyCode::Left),
                        "right" => Some(KeyCode::Right),
                        "up" => Some(KeyCode::Up),
                        "down" => Some(KeyCode::Down),
                        "enter" => Some(KeyCode::Enter),
                        "tab" => Some(KeyCode::Tab),
                        "space" => Some(KeyCode::Char(' ')),
                        _ => None,
                    },
                };
                a.picker = Some(p);
                if let Some(code) = action {
                    a.picker_ignore_enter_until = None;
                    a.handle_key(key(code));
                }
            }
            "list" | "workspace" => {
                let path = std::path::Path::new(msg["path"].as_str().ok_or("Select a directory.")?);
                if op == "workspace" {
                    if a.is_loading
                        || a.jobs.running() > 0
                        || a.side.active()
                        || !a.queued.is_empty()
                    {
                        return Err("Finish active work before switching projects.".into());
                    }
                    let dir = a
                        .cwd
                        .join(path)
                        .canonicalize()
                        .ok()
                        .filter(|d| d.is_dir())
                        .ok_or("Folder unavailable.")?;
                    if std::env::var_os("EXOFLOW_BOOTSTRAP_STDIN").is_some()
                        && !dir.starts_with(
                            std::env::current_dir().map_err(|_| "Workspace unavailable.")?,
                        )
                    {
                        return Err("Select a directory in the Android workspace.".into());
                    }
                    if a.cwd != dir {
                        a.new_chat();
                        if a.session_save_failed {
                            return Err("Save failed.".into());
                        }
                        a.cwd = dir;
                        a.refresh_counts();
                        a.render_cache.invalidate_file_suggestions();
                        a.full_access = false;
                        a.allow_all_tools_override = false;
                        a.remote.stop();
                        self.folder = ".".into();
                    }
                } else {
                    let root = a.cwd.canonicalize().map_err(|_| "Workspace unavailable.")?;
                    let target = snapshot::checked_path(&root, path)?;
                    if !target.is_dir() {
                        return Err("Choose a directory.".into());
                    }
                    snapshot::invalidate_files();
                    self.folder = target;
                }
            }
            "preferences" => {
                let ui = crate::migration::preferences(&msg["mobileUi"].to_string())
                    .map_err(|_| "Invalid preferences.")?;
                let mut config = settings::load();
                config["mobileUi"] = ui.clone();
                settings::save(&config).map_err(|_| "Could not save preferences.")?;
                a.settings["mobileUi"] = ui;
            }
            _ => return Err("Action unavailable in the current session.".into()),
        }
        Ok(())
    }
    fn dispatch(&mut self, msg: Value) -> Value {
        let mut reply = json!({"ok":true,"version":1});
        // Chess has its own request IDs and must not consume drafts, advance
        // dialog IDs, or send events through the agent turn reducer.
        if matches!(msg["op"].as_str(), Some("chess" | "chess_cancel")) {
            if self.app.screen == Screen::OnboardingUsername {
                return json!({"ok":false,"error":"Enter a valid username first."});
            }
            match self.chess.request(&msg, &self.app.settings) {
                Ok(true) => self.bump(),
                Ok(false) => {}
                Err(error) => return json!({"ok":false,"error":error}),
            }
        } else if msg["op"] != "state" {
            let before = self.app.session_id.clone();
            if let Err(error) = self.apply(&msg) {
                return json!({"ok":false,"error":error});
            }
            if self.app.should_quit {
                return json!({"ok":true,"stopped":true});
            }
            if !self.app.input.is_empty()
                && self.app.exo_login.is_none()
                && !self.app.shell_sensitive
            {
                reply["draft"] = json!(self.app.input);
                self.app.clear_input_state();
            }
            if before != self.app.session_id {
                self.remember()
            }
            if !matches!(msg["op"].as_str(), Some("filter" | "key")) {
                self.dialog = self.dialog.wrapping_add(1);
            }
            self.bump();
        }
        if self.last_refresh.elapsed() >= Duration::from_secs(4) {
            self.bump();
        }
        if msg["revision"] != self.revision {
            reply["state"] = snapshot::build(&self.app, self.dialog, &self.folder);
            reply["state"]["chess"] = self.chess.state.clone();
            self.trash_status(&mut reply["state"]);
            self.last_refresh = Instant::now();
        }
        reply["revision"] = json!(self.revision);
        reply
    }
}

pub(crate) async fn serve() -> io::Result<()> {
    let listener = tokio::net::TcpListener::bind(ADDR).await?;
    let secret = if std::env::var_os("EXOFLOW_BOOTSTRAP_STDIN").is_some() {
        use std::io::Read;
        let mut line = [0u8; 65];
        io::stdin().read_exact(&mut line)?;
        if line[64] != b'\n' {
            return Err(io::Error::other("Missing runtime authorization"));
        }
        Secret::parse(std::str::from_utf8(&line).map_err(io::Error::other)?)?
    } else {
        Secret::local(&config_dir().join("runtime"))?
    };
    let mut d = Driver::init()?;
    let (tx, mut rx) = mpsc::channel::<Request>(8);
    let slots = Arc::new(tokio::sync::Semaphore::new(4));
    // Keep only weak handles so dropping a client also frees its descriptor.
    // On shutdown interrupt pending reads, but allow the Stop reply to drain.
    let mut clients = Vec::<std::sync::Weak<TcpStream>>::new();
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    eprintln!("ExoFlow TUI · authenticated local runtime on {ADDR}");
    #[cfg(unix)]
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let shutdown = async {
        #[cfg(unix)]
        tokio::select! {_=terminate.recv()=>{},_=tokio::signal::ctrl_c()=>{}}
        #[cfg(not(unix))]
        let _ = tokio::signal::ctrl_c().await;
    };
    tokio::pin!(shutdown);
    while !d.app.should_quit {
        let a = &mut d.app;
        if a.screen == Screen::Chat
            && !a.is_loading
            && !a.plugin_health.required()
            && a.validation.is_none()
            && a.queue_ready()
            && let Some(text) = a.queued.pop_front()
        {
            a.submit(text);
            d.revision += 1;
        }
        tokio::select! {
            _=&mut shutdown=>break,
            socket=listener.accept()=>{
                let (sock,_)=socket?;
                if let Ok(permit)=slots.clone().try_acquire_owned(){
                    let key=secret.clone();let sender=tx.clone();
                    let stream=sock.into_std()?;stream.set_nonblocking(false)?;
                    clients.retain(|client| client.strong_count() > 0);
                    let control = Arc::new(stream.try_clone()?);
                    clients.push(Arc::downgrade(&control));
                    tokio::task::spawn_blocking(move || {
                        let _permit = permit;
                        let _control = control;
                        let _ = connection(stream, &key, sender);
                    });
                }
            }
            Some(request)=rx.recv()=>{
                if request.reply.is_closed(){continue}
                let value=d.dispatch(request.data);
                let bytes=serde_json::to_vec(&value)?;
                let _=request.reply.send(if bytes.len()<=MAX_STATE{bytes}else{br#"{"ok":false,"error":"Session preview is too large."}"#.to_vec()});
            }
            _=d.chess.finish()=>d.bump(),
            Some(event)=d.app.events_rx.recv()=>{
                let active=d.app.is_loading;
                let was_modal=d.modal();
                d.app.handle_chat_event(event);
                if was_modal!=d.modal(){d.dialog=d.dialog.wrapping_add(1)}
                if active&&!d.app.is_loading{d.remember()}
                d.bump();
            }
            _=tick.tick()=>{
                if d.app.sync_peers(){d.bump();}
                d.app.metrics.sample();
            }
        }
    }
    drop(rx);
    for stream in clients.into_iter().filter_map(|s| s.upgrade()) {
        let _ = stream.shutdown(std::net::Shutdown::Read);
    }
    d.app.shutdown().await?;
    d.remember();
    Ok(())
}
