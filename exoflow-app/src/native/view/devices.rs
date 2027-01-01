//! A remote session is a read-only projection. Submitting a proposal never
//! invokes the local turn driver or grants permission for a tool.
use super::*;
use reqwest::{Certificate, StatusCode};
use serde::Deserialize;
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

const MAX_REPLY: usize = 256 * 1024;
const BAD_RESPONSE: &str = "Invalid ExoFlow host response.";

#[derive(Default)]
struct Credentials {
    origin: String,
    token: String,
    ca: String,
}

struct Connection {
    url: reqwest::Url,
    http: reqwest::Client,
}

impl Credentials {
    fn connect(&self) -> Result<Connection, &'static str> {
        let url = reqwest::Url::parse(&self.origin)
            .ok()
            .filter(|v| {
                v.scheme() == "https"
                    && v.path() == "/"
                    && v.host().is_some()
                    && v.query().is_none()
                    && v.fragment().is_none()
                    && v.username().is_empty()
                    && v.password().is_none()
                    && !self.origin.chars().any(char::is_whitespace)
                    && self
                        .origin
                        .strip_prefix("https://")
                        .is_some_and(|s| !s.trim_end_matches('/').contains('/'))
                    && self.origin.len() <= 1024
                    && !self.origin.contains(['@', '\\'])
                    && !self.origin.chars().any(char::is_control)
            })
            .ok_or("Use an HTTPS origin with no path or credentials.")?;
        if self.token.len() != 64 || !self.token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Paste the 64-character pairing token from the host.");
        }
        let mut http = reqwest::Client::builder()
            .https_only(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(10));
        if !self.ca.is_empty() {
            if self.ca.len() > 16384
                || !self.ca.starts_with("-----BEGIN CERTIFICATE-----")
                || !self.ca.ends_with("-----END CERTIFICATE-----")
                || self.ca.matches("-----BEGIN ").count() != 1
            {
                return Err("Paste one public CA certificate in PEM format.");
            }
            let cert = Certificate::from_pem(self.ca.as_bytes())
                .map_err(|_| "Invalid public certificate.")?;
            http = http
                .tls_built_in_root_certs(false)
                .add_root_certificate(cert);
        }
        Ok(Connection {
            url,
            http: http
                .build()
                .map_err(|_| "Could not initialize TLS. Check the CA certificate.")?,
        })
    }
}

#[derive(Deserialize)]
struct Message {
    role: String,
    text: String,
}
#[derive(Deserialize)]
struct Snapshot {
    version: u8,
    session: String,
    model: String,
    running: bool,
    messages: Vec<Message>,
    stream: String,
}
impl Snapshot {
    fn valid(&self) -> bool {
        self.version == 1
            && !self.session.is_empty()
            && self.session.len() <= 80
            && self
                .session
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            && self.model.len() <= 512
            && !self.model.chars().any(char::is_control)
            && self.messages.len() <= 12
            && self.stream.len() <= 32768
            && self
                .messages
                .iter()
                .all(|m| matches!(m.role.as_str(), "assistant" | "user") && m.text.len() <= 16384)
    }
}

fn proposal(prompt: &str) -> Result<Vec<u8>, &'static str> {
    let prompt = prompt.trim();
    if prompt.is_empty()
        || prompt.starts_with(['/', '!'])
        || prompt.chars().any(|c| c.is_control() && c != '\n')
    {
        return Err("Enter a plain text prompt. Remote commands are disabled.");
    }
    let mut id = [0; 16];
    getrandom::fill(&mut id).map_err(|_| "Could not create a request ID.")?;
    let body =
        serde_json::to_vec(&serde_json::json!({"version":1,"id":hex::encode(id),"prompt":prompt}))
            .map_err(|_| BAD_RESPONSE)?;
    if body.len() > 8192 {
        return Err("Shorten the prompt to fit the 8 KiB request limit.");
    }
    Ok(body)
}

enum Reply {
    Snapshot(Snapshot),
    Proposed,
    Failed(&'static str),
    Revoked,
}
async fn receive(request: reqwest::RequestBuilder, submitting: bool) -> Reply {
    let Ok(mut response) = request.send().await else {
        return Reply::Failed(if submitting {
            "Delivery uncertain. Check with the host before sending again."
        } else {
            "Could not reach the host securely. Check the address and CA."
        });
    };
    match response.status() {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => return Reply::Revoked,
        StatusCode::CONFLICT => {
            return Reply::Failed("Host already has a proposal pending. Review it on the host.");
        }
        StatusCode::OK if !submitting => {}
        StatusCode::ACCEPTED if submitting => {}
        _ => return Reply::Failed("Host rejected the request. Check the service and pairing."),
    }
    let mut data = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) if data.len() + chunk.len() <= MAX_REPLY => {
                data.extend_from_slice(&chunk)
            }
            Ok(None) => break,
            _ => return Reply::Failed(BAD_RESPONSE),
        }
    }
    if submitting {
        if serde_json::from_slice::<serde_json::Value>(&data)
            .is_ok_and(|v| v["status"] == "awaiting_host")
        {
            return Reply::Proposed;
        }
    } else if let Ok(snapshot) = serde_json::from_slice::<Snapshot>(&data)
        && snapshot.valid()
    {
        return Reply::Snapshot(snapshot);
    }
    Reply::Failed(BAD_RESPONSE)
}

struct Pending {
    result: oneshot::Receiver<Reply>,
    task: tokio::task::JoinHandle<()>,
    submitting: bool,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Default)]
pub(super) struct Devices {
    credentials: Credentials,
    name: String,
    adding: bool,
    runtime: Option<tokio::runtime::Runtime>,
    connection: Option<Connection>,
    pending: Option<Pending>,
    snapshot: Option<Snapshot>,
    draft: String,
    notice: &'static str,
    error: &'static str,
    next: Option<Instant>,
    failures: u32,
}
impl Devices {
    pub(super) fn disconnect(&mut self) {
        self.adding = false;
        self.pending = None;
        self.connection = None;
        if let Some(rt) = self.runtime.take() {
            rt.shutdown_background();
        }
        self.snapshot = None;
        self.draft.clear();
        self.next = None;
        self.failures = 0;
        self.credentials.token.clear();
        self.notice = "";
        self.error = "";
    }
    pub(super) fn cancel_form(&mut self) {
        if self.adding {
            self.disconnect();
            self.credentials = Credentials::default();
            self.name.clear();
        }
    }
    fn connect(&mut self) {
        self.credentials.origin = self.credentials.origin.trim().into();
        if !self.credentials.origin.contains("://") {
            self.credentials.origin.insert_str(0, "https://");
        }
        self.credentials.token = self.credentials.token.trim().into();
        self.credentials.ca = self.credentials.ca.trim().into();
        let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
        else {
            self.error = "Could not start the remote connection worker.";
            return;
        };
        let connection = {
            let _enter = rt.enter();
            self.credentials.connect()
        };
        match connection {
            Ok(connection) => {
                self.runtime = Some(rt);
                self.connection = Some(connection);
                self.notice = "Connecting…";
                self.error = "";
                self.next = Some(Instant::now());
            }
            Err(e) => self.error = e,
        }
    }
    fn send(&mut self, ctx: &egui::Context, body: Option<Vec<u8>>) {
        let Some(c) = &self.connection else { return };
        if self.pending.is_some() {
            return;
        }
        let mut url = c.url.clone();
        let submitting = body.is_some();
        let request = if let Some(body) = body {
            url.set_path("/v1/prompts");
            c.http
                .post(url)
                .header("Content-Type", "application/json")
                .body(body)
        } else {
            url.set_path("/v1/session");
            c.http.get(url)
        }
        .bearer_auth(&self.credentials.token);
        let (tx, result) = oneshot::channel();
        let ctx = ctx.clone();
        let Some(rt) = self.runtime.as_ref() else {
            return;
        };
        let task = rt.spawn(async move {
            let _ = tx.send(receive(request, submitting).await);
            ctx.request_repaint();
        });
        self.pending = Some(Pending {
            result,
            task,
            submitting,
        });
    }
    pub(super) fn tick(&mut self, ctx: &egui::Context) {
        if let Some(wait) = &mut self.pending {
            let submitting = wait.submitting;
            let result = match wait.result.try_recv() {
                Ok(reply) => reply,
                Err(oneshot::error::TryRecvError::Empty) => return,
                Err(oneshot::error::TryRecvError::Closed) => {
                    Reply::Failed("Connection interrupted.")
                }
            };
            self.pending = None;
            let interval = match result {
                Reply::Snapshot(snapshot) => {
                    if let Some(last) = &self.snapshot
                        && last.session != snapshot.session
                    {
                        self.disconnect();
                        self.error = "The remote session changed. Pair again.";
                        return;
                    }
                    self.failures = 0;
                    self.error = "";
                    if self.snapshot.is_none() {
                        self.notice = "Connected";
                        self.adding = false;
                    }
                    let secs = if snapshot.running { 1 } else { 6 };
                    self.snapshot = Some(snapshot);
                    secs
                }
                Reply::Proposed => {
                    self.notice = "Proposal sent for host review.";
                    self.error = "";
                    self.draft.clear();
                    1
                }
                Reply::Revoked => {
                    self.disconnect();
                    self.error = "Access denied. Check the active host session or pair again.";
                    return;
                }
                Reply::Failed(e) => {
                    if submitting {
                        self.notice = e;
                        3
                    } else if self.snapshot.is_none() {
                        self.disconnect();
                        self.adding = true;
                        self.error = e;
                        self.notice = "";
                        return;
                    } else {
                        self.error = e;
                        self.failures = self.failures.saturating_add(1);
                        (2_u64.pow(self.failures.min(6))).min(60)
                    }
                }
            };
            self.next = Some(Instant::now() + Duration::from_secs(interval));
        }
        if let Some(t) = self.next {
            if t <= Instant::now() {
                self.send(ctx, None);
            } else {
                ctx.request_repaint_after(t.saturating_duration_since(Instant::now()));
            }
        }
    }
}
fn action(ui: &mut Ui, c: Colors, label: &str, enabled: bool) -> bool {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(label).font(medium(14.)).color(c.base))
            .corner_radius(23)
            .fill(c.text)
            .min_size(vec2(114., 44.)),
    )
    .clicked()
}
#[cfg(target_os = "android")]
fn paste(ui: &mut Ui, field: &mut String, token: bool, error: &mut &'static str) {
    if !ui
        .button(if token {
            "Paste token"
        } else {
            "Paste certificate"
        })
        .clicked()
    {
        return;
    }
    let input = crate::native_android::pairing_clipboard().unwrap_or_default();
    let input = input.trim();
    if token {
        if input.len() != 64 || !input.bytes().all(|b| b.is_ascii_hexdigit()) {
            *error = "Copy the 64-character pairing token first.";
            return;
        }
    } else if input.len() > 16384
        || !input.starts_with("-----BEGIN CERTIFICATE-----")
        || !input.ends_with("-----END CERTIFICATE-----")
        || input.matches("-----BEGIN ").count() != 1
        || input.contains("PRIVATE KEY")
    {
        *error = "Copy one public PEM certificate first.";
        return;
    }
    *field = input.to_owned();
    *error = "";
}

fn add_device(d: &mut Devices, ui: &mut Ui, c: Colors) {
    Frame::new()
        .fill(c.surface)
        .corner_radius(22)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 9.;
            ui.label(RichText::new("Add a computer").font(bold(20.)));
            ui.label(
                RichText::new("Follow a remote chat and send prompts for the host to approve.")
                    .color(c.muted),
            );
            ui.add_enabled_ui(d.pending.is_none(), |ui| {
                for (label, hint, value, limit, secret) in [
                    ("Device name", "My laptop", &mut d.name, 48, false),
                    (
                        "Host address",
                        "https://192.168.1.20:3211",
                        &mut d.credentials.origin,
                        1024,
                        false,
                    ),
                    (
                        "Pairing token",
                        "Paste the token from the host",
                        &mut d.credentials.token,
                        64,
                        true,
                    ),
                ] {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(label).font(medium(14.)));
                        #[cfg(target_os = "android")]
                        if secret {
                            paste(ui, value, true, &mut d.error);
                        }
                    });
                    ui.add(
                        TextEdit::singleline(value)
                            .password(secret)
                            .char_limit(limit)
                            .desired_width(f32::INFINITY)
                            .margin(egui::Margin::symmetric(12, 11))
                            .hint_text(hint),
                    );
                }
                ui.collapsing("Private CA certificate", |ui| {
                    #[cfg(target_os = "android")]
                    paste(ui, &mut d.credentials.ca, false, &mut d.error);
                    ui.add(
                        TextEdit::multiline(&mut d.credentials.ca)
                            .desired_width(f32::INFINITY)
                            .desired_rows(4)
                            .char_limit(16384)
                            .hint_text("Verified public PEM certificate"),
                    );
                });
            });
            ui.label(
                RichText::new("The token stays in memory until you disconnect.")
                    .color(c.muted)
                    .font(font(13.)),
            );
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(
                        egui::Button::new("Cancel")
                            .min_size(vec2(88., 44.))
                            .corner_radius(22),
                    )
                    .clicked()
                {
                    d.cancel_form();
                }
                let ready = d.pending.is_none()
                    && !d.name.trim().is_empty()
                    && !d.credentials.origin.trim().is_empty()
                    && !d.credentials.token.is_empty();
                if action(ui, c, "Connect", ready) {
                    d.connect();
                    d.tick(ui.ctx());
                }
            });
        });
    ui.add_space(10.);
    ui.collapsing("How to pair", |ui| {
        ui.label("On the host, prepare a TLS identity for its private IP. In the interactive ExoFlow TUI, replace IP with that address.");
        ui.monospace("/remote on IP:3211\n/remote pair phone");
        ui.label("Transfer the token securely. For a private certificate, verify the public host.pem fingerprint before pasting. Never paste host.key.");
    });
}

pub(super) fn show(app: &mut Native, ui: &mut Ui, c: Colors) {
    let d = &mut app.view.devices;
    let mut local = false;
    let mut session = None;
    ScrollArea::vertical()
        .id_salt(("peers", d.adding, d.snapshot.is_some()))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !d.notice.is_empty() {
                ui.label(RichText::new(d.notice).font(medium(14.)).color(c.muted));
            }
            if !d.error.is_empty() {
                ui.colored_label(c.error, d.error);
            }
            if d.adding {
                add_device(d, ui, c);
                return;
            }
            ui.add_space(8.);
            Frame::new()
                .fill(c.surface)
                .inner_margin(10)
                .corner_radius(22)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let label = if cfg!(target_os = "android") {
                        "This phone"
                    } else {
                        "This computer"
                    };
                    local = panels::row(
                        ui,
                        c,
                        &format!("{label}   ·   Local session"),
                        "\u{e30a}",
                        false,
                    );
                    if d.connection.is_none()
                        && panels::row(ui, c, "Add a computer", "\u{e145}", false)
                    {
                        d.credentials = Default::default();
                        d.name.clear();
                        d.adding = true;
                        d.error = "";
                        d.notice = "";
                    }
                });
            ui.add_space(10.);
            if let Some(snapshot) = &d.snapshot {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(d.name.trim()).font(bold(19.)));
                    if ui.button("Disconnect").clicked() {
                        local = true;
                    }
                });
                ui.label(
                    RichText::new(&d.credentials.origin)
                        .font(font(13.))
                        .color(c.muted),
                );
                ui.label(
                    RichText::new(format!(
                        "{} · {}",
                        snapshot.model,
                        if !d.error.is_empty() {
                            "Last known session"
                        } else if snapshot.running {
                            "Working"
                        } else {
                            "Connected"
                        }
                    ))
                    .color(c.muted),
                );
                for msg in &snapshot.messages {
                    ui.label(
                        RichText::new(if msg.role == "user" {
                            "Host"
                        } else {
                            "ExoFlow"
                        })
                        .font(medium(13.))
                        .color(c.accent),
                    );
                    ui.add(egui::Label::new(&msg.text).wrap().selectable(true));
                }
                if !snapshot.stream.is_empty() {
                    ui.add(egui::Label::new(&snapshot.stream).wrap());
                }
                let posting = d.pending.as_ref().is_some_and(|p| p.submitting);
                ui.add_enabled(
                    !posting,
                    TextEdit::multiline(&mut d.draft)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .char_limit(8192)
                        .hint_text("Suggest a prompt for host approval"),
                );
                if action(
                    ui,
                    c,
                    "Send for review",
                    d.error.is_empty() && d.pending.is_none() && !d.draft.trim().is_empty(),
                ) {
                    match proposal(&d.draft) {
                        Ok(body) => d.send(ui.ctx(), Some(body)),
                        Err(e) => d.notice = e,
                    }
                }
            } else {
                ui.label(
                    RichText::new("Local sessions")
                        .font(medium(14.))
                        .color(c.muted),
                );
                if rows(app.state, "sessions").is_empty() {
                    ui.label(RichText::new("Start a chat on this device or connect a computer to follow its current session.").color(c.muted));
                }
                for entry in rows(app.state, "sessions") {
                    let id = text(entry, "id");
                    if panels::row(
                        ui,
                        c,
                        text(entry, "title"),
                        "\u{e0cb}",
                        id == text(app.state, "session"),
                    ) {
                        session = Some(id.to_owned());
                    }
                }
                ui.add_space((ui.available_height() - 56.).max(8.));
                if ui.add_enabled(!app.busy,egui::Button::new(RichText::new("New chat").color(c.base).font(medium(15.))).corner_radius(24).fill(c.accent).min_size(vec2(ui.available_width(),46.))).clicked() {
                    session = Some(String::new());
                }
            }
        });
    if local {
        d.disconnect();
        app.view.page = Page::Chat;
    }
    if let Some(id) = session {
        if id.is_empty() {
            command(app, "/new");
        } else if id == text(app.state, "session") || app.dispatch(json!({"op":"session","id":id}))
        {
            app.view.page = Page::Chat;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_clean_https_origin_token_and_public_certificate() {
        let mut credentials = Credentials {
            token: "a".repeat(64),
            ..Default::default()
        };
        for origin in [
            "http://127.0.0.1",
            "https://user:pass@host",
            "https://host/path",
            "https://host/?token=bad",
            "https://host/#bad",
        ] {
            credentials.origin = origin.into();
            assert!(credentials.connect().is_err());
        }
        credentials.origin = "https://host".into();
        credentials.ca = "-----BEGIN PRIVATE KEY-----".into();
        assert!(credentials.connect().is_err());
        credentials.ca.clear();
        credentials.token.pop();
        assert!(credentials.connect().is_err());
    }

    #[test]
    fn proposals_are_bounded_plain_text_with_unique_ids() {
        for input in ["", " /remote on", " !hello", "hi\0", &"界".repeat(3000)] {
            assert!(proposal(input).is_err());
        }
        let make = || {
            serde_json::from_slice::<serde_json::Value>(&proposal(" hello\nworld ").unwrap())
                .unwrap()
        };
        let v = make();
        assert_eq!(v["version"], 1);
        assert_eq!(v["prompt"], "hello\nworld");
        assert_ne!(v["id"], make()["id"]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "Set EXOFLOW_TEST_TUI to the standalone exoflow-tui binary"]
    fn pair_to_real_host() {
        use std::io::{BufRead, BufReader, Write};
        use std::process::{Command, Stdio};
        fn wait(d: &mut Devices, ctx: &egui::Context) {
            let end = Instant::now() + Duration::from_secs(12);
            loop {
                d.tick(ctx);
                if d.pending.is_none() {
                    break;
                }
                assert!(Instant::now() < end, "peer request timeout");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        let exe = std::env::var_os("EXOFLOW_TEST_TUI").unwrap();
        let mut child = Command::new("python3")
            .args(["-B", "tests/remote_host.py"])
            .arg(exe)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut input = child.stdin.take().unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let creds: Value = serde_json::from_str(&line).unwrap();
        let ctx = egui::Context::default();
        let mut d = Devices::default();
        d.credentials.origin = text(&creds, "origin").into();
        d.credentials.token = text(&creds, "token").into();
        d.connect();
        wait(&mut d, &ctx);
        assert!(d.snapshot.is_none() && !d.error.is_empty());
        d.credentials.token = text(&creds, "token").into();
        d.credentials.ca = text(&creds, "ca").into();
        d.connect();
        wait(&mut d, &ctx);
        assert!(d.snapshot.is_some(), "{}", d.error);
        d.send(&ctx, Some(proposal("Inspect sample").unwrap()));
        wait(&mut d, &ctx);
        assert_eq!(d.notice, "Proposal sent for host review.");
        writeln!(input, "revoke").unwrap();
        line.clear();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "revoked");
        d.send(&ctx, None);
        wait(&mut d, &ctx);
        assert!(d.connection.is_none() && d.snapshot.is_none() && d.credentials.token.is_empty());
        drop(input);
        assert!(child.wait().unwrap().success());
    }
}
