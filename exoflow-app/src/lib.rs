//! Native renderer and local process supervisor. All model and tool requests
//! go through the companion TUI. No provider SDK is linked into this crate.
mod native;
#[cfg(target_os = "android")]
mod native_android;
use eframe::egui;
use exoflow_link::{Channel, MAX_STATE, Secret};
use serde_json::{Value, json};
use std::{
    fs, io,
    path::PathBuf,
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Duration, Instant},
};

fn private_root() -> PathBuf {
    #[cfg(target_os = "android")]
    {
        native_android::private_home().join("runtime")
    }
    #[cfg(not(target_os = "android"))]
    {
        let root = ["EXOFLOW_HOME", "EXOFLOW_DATA_DIR", "EXOCODE_HOME"]
            .into_iter()
            .filter_map(std::env::var_os)
            .find(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                #[cfg(target_os = "windows")]
                {
                    std::env::var_os("LOCALAPPDATA")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| {
                            std::env::home_dir()
                                .unwrap_or_default()
                                .join("AppData/Local")
                        })
                        .join("Exocore/ExoFlow")
                }
                #[cfg(not(target_os = "windows"))]
                {
                    std::env::home_dir()
                        .unwrap_or_default()
                        .join("exocore/exoflow")
                }
            });
        root.join("runtime")
    }
}
#[cfg(not(target_os = "android"))]
fn launch() -> io::Result<std::process::Child> {
    use std::process::{Command, Stdio};
    let name = if cfg!(windows) {
        "exoflow-tui.exe"
    } else {
        "exoflow-tui"
    };
    let bin = std::env::current_exe()?.with_file_name(name);
    #[cfg(target_os = "linux")]
    let bin = if bin.is_file() {
        bin
    } else {
        PathBuf::from("/usr/bin/exoflow-tui")
    };
    if !bin.is_file() {
        return Err(io::Error::other(
            "Install exoflow-tui alongside exoflow-app.",
        ));
    }
    let mut cmd = Command::new(bin);
    if let Some(home) = std::env::home_dir()
        && std::env::current_dir()? == home
    {
        let workspace = home.join("workspace");
        fs::create_dir_all(&workspace)?;
        cmd.current_dir(workspace);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.arg("--allow-remote")
        .env_remove("EXOFLOW_BOOTSTRAP_STDIN")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
}
enum Action {
    Start(bool),
    Attach,
    Request(Value),
    Exit,
}
// A live service owns any installation in progress. Never launch another
// installer while reattaching, or when Stop has disabled auto-start.
fn on_open(attach: bool, auto_start: bool, ready: bool) -> Option<Action> {
    if attach {
        Some(Action::Attach)
    } else {
        auto_start.then_some(Action::Start(!ready))
    }
}

#[test]
fn first_launch_installs_once_and_respects_stop() {
    assert!(matches!(
        on_open(false, true, false),
        Some(Action::Start(true))
    ));
    assert!(matches!(
        on_open(false, true, true),
        Some(Action::Start(false))
    ));
    for ready in [false, true] {
        assert!(on_open(false, false, ready).is_none());
        for auto in [false, true] {
            assert!(matches!(on_open(true, auto, ready), Some(Action::Attach)));
        }
    }
}

enum Update {
    State(Value),
    Message(String, bool, Option<String>),
    Stopped,
}
struct Worker {
    ctx: egui::Context,
    updates: SyncSender<Update>,
    input: Receiver<Action>,
    key: Secret,
    socket: Option<Channel>,
    #[cfg(not(target_os = "android"))]
    child: Option<std::process::Child>,
    #[cfg(not(target_os = "android"))]
    keep_file: PathBuf,
    running: bool,
    revision: Value,
    active: bool,
}
impl Worker {
    fn notify(&self, update: Update) {
        let _ = self.updates.send(update);
        self.ctx.request_repaint();
    }
    fn request(&mut self, request: &Value) -> io::Result<Value> {
        if self.socket.is_none() {
            self.socket = Some(Channel::connect(&self.key)?);
            self.revision = Value::Null;
        }
        let socket = self.socket.as_mut().unwrap();
        socket.send(&serde_json::to_vec(request)?)?;
        let reply = socket.receive(MAX_STATE)?;
        if reply["ok"].as_bool().is_none() {
            return Err(io::Error::other("Unknown local service"));
        }
        Ok(reply)
    }
    fn begin(&mut self, install: bool) -> Result<(), String> {
        self.socket = None;
        self.revision = Value::Null;
        match Channel::connect(&self.key) {
            Ok(c) => {
                self.socket = Some(c);
                return Ok(());
            }
            Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {}
            Err(_) => {
                return Err(
                    "Local port 3210 is busy or authorization failed. Check the existing TUI."
                        .into(),
                );
            }
        }
        #[cfg(target_os = "android")]
        {
            native_android::start(install, &self.key.hex())?;
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = install;
            if self
                .child
                .as_mut()
                .is_none_or(|c| !matches!(c.try_wait(), Ok(None)))
            {
                self.child =
                    Some(launch().map_err(|e| format!("Could not start the local TUI. {e}"))?);
            }
        }
        Ok(())
    }
    fn stop(&mut self) {
        #[cfg(not(target_os = "android"))]
        if self.socket.is_some() || self.running {
            let _ = self.request(&json!({"op":"stop"}));
        }
        self.socket = None;
        #[cfg(target_os = "android")]
        native_android::stop();
        #[cfg(not(target_os = "android"))]
        if let Some(mut child) = self.child.take() {
            for _ in 0..60 {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
            }
            let _ = child.wait();
        }
        self.running = false;
        self.notify(Update::Stopped);
    }
    fn run(mut self) {
        let mut interval = Duration::ZERO;
        let mut deadline = Instant::now();
        #[cfg(not(target_os = "android"))]
        let mut restarts = 0;
        let mut was_connected = false;
        loop {
            let command = if self.running {
                match self.input.recv_timeout(interval) {
                    Ok(cmd) => cmd,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        Action::Request(json!({"op":"state","revision":self.revision}))
                    }
                    Err(_) => Action::Exit,
                }
            } else {
                self.input.recv().unwrap_or(Action::Exit)
            };
            let data = match command {
                Action::Exit => {
                    #[cfg(not(target_os = "android"))]
                    if self.child.is_some()
                        && !self.active
                        && !fs::read(&self.keep_file).is_ok_and(|b| b == b"1")
                    {
                        self.stop();
                    }
                    break;
                }
                Action::Attach => {
                    // Never launch a process to fulfil a read-only reattachment.
                    self.socket = None;
                    self.revision = Value::Null;
                    self.running = true;
                    interval = Duration::ZERO;
                    deadline = Instant::now() + Duration::from_secs(12);
                    #[cfg(not(target_os = "android"))]
                    {
                        restarts = 2;
                    }
                    continue;
                }
                Action::Start(install) => {
                    #[cfg(not(target_os = "android"))]
                    {
                        restarts = 0;
                    }
                    was_connected = false;
                    if let Err(e) = self.begin(install) {
                        self.running = false;
                        self.notify(Update::Message(e, false, None));
                        continue;
                    }
                    self.running = true;
                    deadline = Instant::now()
                        + Duration::from_secs(if cfg!(target_os = "android") { 180 } else { 12 });
                    interval = Duration::from_millis(120);
                    continue;
                }
                Action::Request(v) => v,
            };
            if data["op"] == "stop" {
                self.stop();
                continue;
            }
            let poll = data["op"] == "state";
            let draft = || {
                if matches!(data["op"].as_str(), Some("prompt" | "edit_prompt")) {
                    data["text"].as_str().map(str::to_owned)
                } else {
                    None
                }
            };
            if !self.running {
                self.notify(Update::Message("Runtime stopped.".into(), false, draft()));
                continue;
            }
            match self.request(&data) {
                Ok(reply) if reply["stopped"] == true => {
                    self.socket = None;
                    self.running = false;
                    self.notify(Update::Stopped);
                }
                Ok(reply) if reply["ok"] == true => {
                    was_connected = true;
                    #[cfg(not(target_os = "android"))]
                    {
                        restarts = 0;
                    }
                    if let Some(r) = reply["revision"].as_u64() {
                        self.revision = json!(r);
                    }
                    if !reply["state"].is_null() {
                        self.active = reply["state"]["running"] == true
                            || reply["state"]["queued"].as_u64().unwrap_or(0) > 0;
                    }
                    interval = Duration::from_millis(if self.active { 135 } else { 1000 });
                    deadline = Instant::now() + Duration::from_secs(10);
                    if !poll || !reply["state"].is_null() {
                        let mut reply = reply;
                        reply["action"] = json!(!poll);
                        self.notify(Update::State(reply));
                    }
                }
                Ok(reply) => self.notify(Update::Message(
                    reply["error"].as_str().unwrap_or("Request refused").into(),
                    true,
                    draft(),
                )),
                Err(e) => {
                    let lost = self.socket.take().is_some();
                    // The old success deadline can expire while Android suspends
                    // the window. Measure recovery from the first *failed* poll.
                    if was_connected {
                        was_connected = false;
                        deadline = Instant::now() + Duration::from_secs(10);
                    }
                    self.revision = Value::Null;
                    #[cfg(target_os = "android")]
                    if native_android::stopped() {
                        self.running = false;
                        self.notify(Update::Stopped);
                        continue;
                    }
                    if !poll || lost {
                        self.notify(Update::Message(
                            if poll {
                                "Reconnecting to local runtime…"
                            } else {
                                "Connection lost. Check session history before resending."
                            }
                            .into(),
                            false,
                            draft(),
                        ));
                    }
                    #[cfg(target_os = "android")]
                    {
                        // The service alone supervises the guest. Do not replay the
                        // failed request or start another guest on a stale socket.
                        let _ = e;
                        interval = if Instant::now() > deadline {
                            Duration::from_secs(2)
                        } else {
                            Duration::from_millis(500)
                        };
                    }
                    #[cfg(not(target_os = "android"))]
                    {
                        if Instant::now() > deadline {
                            if restarts < 2
                                && e.kind() == io::ErrorKind::ConnectionRefused
                                && self.begin(false).is_ok()
                            {
                                restarts += 1;
                                deadline = Instant::now() + Duration::from_secs(12);
                            } else {
                                self.running = false;
                                self.notify(Update::Message(
                                    "Local TUI unavailable. Check runtime status and retry.".into(),
                                    false,
                                    None,
                                ));
                            }
                        }
                        interval = Duration::from_millis(500);
                    }
                }
            }
        }
    }
}
pub struct Client {
    pub state: Value,
    pub status: String,
    pub connected: bool,
    pub busy: bool,
    pub auto_start: bool,
    #[cfg(not(target_os = "android"))]
    pub keep_alive: bool,
    connected_at: Option<Instant>,
    reconnects: u32,
    pub draft: Option<String>,
    tx: SyncSender<Action>,
    rx: Receiver<Update>,
    root: PathBuf,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Client {
    fn new(ctx: egui::Context) -> Self {
        let root = private_root();
        let auto_start = fs::read(root.join("autostart")).map_or(true, |v| v != b"0");
        let (tx, input) = mpsc::sync_channel(8);
        let (updates, rx) = mpsc::sync_channel(8);
        let mut this = Self {
            state: Value::Null,
            status: "Stopped".into(),
            connected: false,
            busy: false,
            auto_start,
            #[cfg(not(target_os = "android"))]
            keep_alive: fs::read(root.join("keep-runtime")).is_ok_and(|v| v == b"1"),
            connected_at: None,
            reconnects: 0,
            draft: None,
            tx,
            rx,
            root,
            worker: None,
        };
        match Secret::local(&this.root) {
            Ok(key) => {
                #[cfg(not(target_os = "android"))]
                let keep_file = this.root.join("keep-runtime");
                #[cfg(not(target_os = "android"))]
                let attach = !auto_start && this.keep_alive;
                this.worker = Some(std::thread::spawn(move || {
                    Worker {
                        ctx,
                        updates,
                        input,
                        key,
                        socket: None,
                        #[cfg(not(target_os = "android"))]
                        child: None,
                        #[cfg(not(target_os = "android"))]
                        keep_file,
                        running: false,
                        revision: Value::Null,
                        active: false,
                    }
                    .run()
                }));
                #[cfg(target_os = "android")]
                let ready = native_android::installed();
                #[cfg(not(target_os = "android"))]
                let ready = true;
                #[cfg(target_os = "android")]
                let attach = !native_android::stopped();

                match on_open(attach, auto_start, ready) {
                    Some(Action::Attach) => {
                        let _ = this.tx.try_send(Action::Attach);
                        this.status = "Reconnecting to local runtime…".into();
                        this.busy = !ready;
                    }
                    Some(Action::Start(install)) => this.start(install),
                    _ => {}
                }
            }
            Err(e) => this.status = format!("Private runtime storage unavailable. {e}"),
        }
        this
    }
    pub fn send(&mut self, command: Value) {
        if !self.connected
            || self.busy
            || self.tx.try_send(Action::Request(command.clone())).is_err()
        {
            if matches!(command["op"].as_str(), Some("prompt" | "edit_prompt")) {
                self.draft = command["text"].as_str().map(str::to_owned)
            }
            self.status = "Wait for the local TUI.".into();
        } else {
            self.busy = true;
        }
    }
    pub fn set_auto_start(&mut self, on: bool) {
        if fs::write(self.root.join("autostart"), if on { b"1" } else { b"0" }).is_ok() {
            self.auto_start = on
        } else {
            self.status = "Could not save auto-start.".into()
        }
    }
    pub fn start(&mut self, install: bool) {
        if self.tx.try_send(Action::Start(install)).is_ok() {
            self.status = "Starting the local TUI…".into();
            self.busy = true;
        }
    }
    pub fn stop(&mut self) {
        self.set_auto_start(false);
        let _ = self.tx.try_send(Action::Request(json!({"op":"stop"})));
        self.status = "Stopping…".into();
        self.busy = true;
    }
    fn tick(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Update::State(mut v) => {
                    self.connected_at.get_or_insert_with(Instant::now);
                    if !v["state"].is_null() {
                        self.state = v["state"].take();
                    }
                    // First authenticated state completes both start and reattach.
                    if !self.connected || v["action"] == true {
                        self.busy = false;
                    }
                    self.connected = true;
                    if let Some(s) = v["draft"].as_str() {
                        self.draft = Some(s.to_owned())
                    }
                    self.status = "Connected · 127.0.0.1:3210".into();
                }
                Update::Message(msg, connected, draft) => {
                    if !connected && self.connected_at.take().is_some() {
                        self.reconnects = self.reconnects.saturating_add(1);
                    }
                    self.status = msg;
                    self.connected = connected;
                    self.busy = false;
                    if draft.is_some() {
                        self.draft = draft;
                    }
                    if connected {
                        self.state["status"] = json!(self.status);
                    }
                }
                Update::Stopped => {
                    self.connected_at = None;
                    #[cfg(target_os = "android")]
                    {
                        self.auto_start =
                            fs::read(self.root.join("autostart")).map_or(true, |v| v != b"0");
                    }
                    self.status = "Stopped".into();
                    self.state = Value::Null;
                    self.connected = false;
                    self.busy = false;
                }
            }
        }
    }
}
struct Desktop {
    view: native::View,
    client: Client,
}
impl eframe::App for Desktop {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.client.tick();
        #[cfg(target_os = "android")]
        {
            if native_android::RESUMED.swap(false, std::sync::atomic::Ordering::AcqRel) {
                if !self.client.connected && !self.client.busy && !native_android::stopped() {
                    let _ = self.client.tx.try_send(Action::Attach);
                }
                ui.ctx().request_repaint();
            }
            let [l, t, r, b] = native_android::insets();
            let mut rect = ui.available_rect_before_wrap();
            rect.min += egui::vec2(l, t);
            rect.max -= egui::vec2(r, b);
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                self.view.draw(ui, &mut self.client)
            });
            if !self.client.connected {
                ui.ctx().request_repaint_after(Duration::from_millis(600));
            }
        }
        #[cfg(not(target_os = "android"))]
        self.view.draw(ui, &mut self.client);
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        // Release a worker blocked on a full update queue before joining it.
        self.client.rx = mpsc::sync_channel(1).1;
        // A disconnected sender also signals exit if the input queue is full.
        let tx = std::mem::replace(&mut self.client.tx, mpsc::sync_channel(1).0);
        let _ = tx.try_send(Action::Exit);
        drop(tx);
        #[cfg(not(target_os = "android"))]
        if let Some(worker) = self.client.worker.take() {
            let _ = worker.join();
        }
    }
}
fn launch_window(options: eframe::NativeOptions) -> Result<(), String> {
    eframe::run_native(
        "ExoFlow Agent",
        options,
        Box::new(|cc| {
            native::install(&cc.egui_ctx);
            #[cfg(target_os = "android")]
            let _ = native_android::RENDERER.set(cc.egui_ctx.clone());
            Ok(Box::new(Desktop {
                view: Default::default(),
                client: Client::new(cc.egui_ctx.clone()),
            }))
        }),
    )
    .map_err(|e| e.to_string())
}
#[cfg(not(target_os = "android"))]
pub fn run() -> Result<(), String> {
    launch_window(eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ExoFlow Agent")
            .with_app_id("exoflow")
            .with_icon(native::launcher_icon())
            .with_inner_size([1140., 800.])
            .with_min_inner_size([320., 260.]),
        ..Default::default()
    })
}
#[cfg(target_os = "android")]
pub fn run_android(app: android_activity::AndroidApp) -> Result<(), String> {
    launch_window(eframe::NativeOptions {
        android_app: Some(app),
        ..Default::default()
    })
}
