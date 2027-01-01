//! Opt-in, session-scoped remote access. A paired device can read the
//! conversation and propose a prompt. Only the host owner can submit it.
use super::*;
use exoflow_sdk::config::{atomic_write, valid_storage_path};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Request, Response,
    body::{Bytes, Incoming},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use sha2::{Digest, Sha256};
use std::{convert::Infallible, net::SocketAddr, sync::Mutex};
use subtle::ConstantTimeEq;
use tokio_rustls::{
    TlsAcceptor,
    rustls::{
        self,
        pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    },
};

const LIMIT: usize = 8192;
const HOST: &str = "127.0.0.1:3210";
fn dir() -> PathBuf {
    config_dir().join("remote")
}
fn digest(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub(super) struct Device {
    pub name: String,
    hash: String,
    pub session: String,
    workspace: String,
}
#[derive(Default, serde::Deserialize, serde::Serialize)]
struct Registry {
    enabled: bool,
    bind: String,
    devices: Vec<Device>,
}
impl Registry {
    fn load() -> Self {
        let file = dir().join("devices.json");
        if !valid_storage_path(&dir())
            || !fs::symlink_metadata(&file).is_ok_and(|m| m.is_file() && m.len() < 65536)
        {
            return Self::default();
        }
        fs::read(file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    fn save(&self) -> io::Result<()> {
        atomic_write(&dir().join("devices.json"), &serde_json::to_vec(self)?)
    }
}
pub(super) struct Proposal {
    pub name: String,
    session: String,
    pub prompt: String,
}
struct Feed {
    devices: Vec<Device>,
    session: String,
    workspace: String,
    state: Bytes,
    pending: Option<Proposal>,
    seen: VecDeque<String>,
    open: bool,
}
type Shared = Arc<Mutex<Feed>>;
#[derive(Default)]
pub(super) struct Host {
    listener: Option<(CancellationToken, Shared)>,
    pub status: String,
    pub bind: String,
    pub pending: Option<Proposal>,
    revision: Option<(u64, u64, usize, bool)>,
    pub paired: Option<String>,
}
impl Drop for Host {
    fn drop(&mut self) {
        self.stop()
    }
}
impl Host {
    pub fn enabled(&self) -> bool {
        self.listener.is_some()
    }
    pub fn devices(&self) -> Vec<Device> {
        Registry::load().devices
    }
    pub fn stop(&mut self) {
        if let Some((stop, feed)) = self.listener.take() {
            stop.cancel();
            if let Ok(mut guard) = feed.lock() {
                guard.open = false;
                guard.pending = None;
            }
        }
        self.pending = None;
        self.paired = None;
        self.revision = None;
        self.status = "Disconnected".into();
    }
    pub fn disable(&mut self) -> io::Result<()> {
        self.stop();
        let mut saved = Registry::load();
        saved.enabled = false;
        saved.save()
    }
    pub fn restore(&mut self) {
        let cfg = Registry::load();
        self.bind = if cfg.bind.is_empty() {
            HOST.into()
        } else {
            cfg.bind
        };
        if cfg.enabled {
            if let Err(e) = self.start(self.bind.clone(), false) {
                self.status = e.to_string()
            }
        } else {
            self.status = "Remote off".into()
        }
    }
    pub fn start(&mut self, addr: String, persist: bool) -> io::Result<()> {
        let addr = addr
            .parse::<SocketAddr>()
            .map_err(|_| io::Error::other("Use an IP address and port"))?;
        if addr.ip().is_unspecified() || addr.ip().is_multicast() {
            return Err(io::Error::other("Select one explicit local interface"));
        }
        if self.enabled() {
            return Err(io::Error::other("Stop the current listener first"));
        }
        let cert = dir().join("host.pem");
        let key = dir().join("host.key");
        for path in [&cert, &key] {
            if !valid_storage_path(&dir())
                || !fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() <= 65536)
            {
                return Err(io::Error::other(
                    "Create a private TLS identity first. See scripts/remote-identity.sh.",
                ));
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if fs::metadata(&key)?.permissions().mode() & 0o077 != 0 {
                return Err(io::Error::other("Protect host.key with mode 0600"));
            }
        }
        let tls = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(io::Error::other)?
        .with_no_client_auth()
        .with_single_cert(
            CertificateDer::pem_file_iter(cert)
                .map_err(io::Error::other)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(io::Error::other)?,
            PrivateKeyDer::from_pem_file(key).map_err(io::Error::other)?,
        )
        .map_err(io::Error::other)?;
        let sock = std::net::TcpListener::bind(addr)?;
        sock.set_nonblocking(true)?;
        let actual = sock.local_addr()?;
        let listener = tokio::net::TcpListener::from_std(sock)?;
        let mut config = Registry::load();
        self.bind = actual.to_string();
        if persist {
            config.enabled = true;
            config.bind = self.bind.clone();
            config.save()?
        }
        let feed = Arc::new(Mutex::new(Feed {
            devices: config.devices,
            session: String::new(),
            workspace: String::new(),
            state: Bytes::new(),
            pending: None,
            seen: VecDeque::new(),
            open: true,
        }));
        let cancel = CancellationToken::new();
        self.listener = Some((cancel.clone(), feed.clone()));
        self.status = format!("Listening · https://{actual}");
        let acceptor = TlsAcceptor::from(Arc::new(tls));
        tokio::spawn(async move {
            let slots = Arc::new(tokio::sync::Semaphore::new(6));
            loop {
                let incoming = tokio::select! {_=cancel.cancelled()=>break, r=listener.accept()=>r};
                let Ok((sock, _)) = incoming else {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    continue;
                };
                let Ok(permit) = slots.clone().try_acquire_owned() else {
                    continue;
                };
                let (acceptor, data, stop) = (acceptor.clone(), feed.clone(), cancel.clone());
                tokio::spawn(async move {
                    let _permit = permit;
                    let serve = async move {
                        if let Ok(stream) = acceptor.accept(sock).await {
                            let _ = http1::Builder::new()
                                .keep_alive(false)
                                .max_buf_size(16384)
                                .serve_connection(
                                    TokioIo::new(stream),
                                    service_fn(move |r| request(r, data.clone())),
                                )
                                .await;
                        }
                    };
                    tokio::select! {_=stop.cancelled()=>{},_=tokio::time::timeout(Duration::from_secs(12),serve)=>{}}
                });
            }
        });
        Ok(())
    }
    pub fn pair(&mut self, name: &str, id: &str, workspace: &std::path::Path) -> io::Result<()> {
        if !self.enabled() {
            return Err(io::Error::other("Enable remote access first"));
        }
        if name.is_empty()
            || name.len() > 32
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
        {
            return Err(io::Error::other(
                "Use a device name with 1–32 letters, digits, - or _",
            ));
        }
        let mut cfg = Registry::load();
        if cfg.devices.len() >= 16 || cfg.devices.iter().any(|v| v.name == name) {
            return Err(io::Error::other("Revoke a device first"));
        }
        let mut b = [0; 32];
        getrandom::fill(&mut b).map_err(|_| io::Error::other("Random source failed"))?;
        let secret = hex::encode(b);
        cfg.devices.push(Device {
            name: name.into(),
            hash: digest(&secret),
            session: id.into(),
            workspace: digest(&workspace.to_string_lossy()),
        });
        cfg.save()?;
        if let Some((_, feed)) = &self.listener {
            feed.lock()
                .map_err(|_| io::Error::other("Listener stopped"))?
                .devices = cfg.devices;
        }
        self.paired = Some(secret);
        Ok(())
    }
    pub fn revoke(&mut self, name: &str) -> io::Result<()> {
        let mut cfg = Registry::load();
        cfg.devices.retain(|p| p.name != name);
        cfg.save()?;
        self.pending = None;
        self.paired = None;
        if let Some((_, feed)) = &self.listener {
            let mut f = feed
                .lock()
                .map_err(|_| io::Error::other("Listener stopped"))?;
            f.pending = None;
            f.devices = cfg.devices;
        }
        Ok(())
    }
}
fn reply(status: u16, body: impl Into<Bytes>) -> Result<Response<Full<Bytes>>, Infallible> {
    Ok(Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .header("cache-control", "no-store")
        .body(Full::new(body.into()))
        .unwrap())
}
async fn request(
    req: Request<Incoming>,
    feed: Shared,
) -> Result<Response<Full<Bytes>>, Infallible> {
    let Some(auth) = req
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .filter(|v| v.len() == 64)
    else {
        return reply(401, "{}");
    };
    let hash = digest(auth);
    let post = req.method() == "POST" && req.uri().path() == "/v1/prompts";
    let read = req.method() == "GET" && req.uri().path() == "/v1/session";
    let proposal = if post {
        let Ok(bytes) = Limited::new(req.into_body(), LIMIT).collect().await else {
            return reply(413, "{}");
        };
        let Ok(v) = serde_json::from_slice::<Value>(&bytes.to_bytes()) else {
            return reply(400, "{}");
        };
        Some(v)
    } else {
        None
    };
    let Ok(mut f) = feed.lock() else {
        return reply(503, "{}");
    };
    if !f.open {
        return reply(503, "{}");
    }
    let Some(d) = f.devices.iter().find(|d| {
        bool::from(d.hash.as_bytes().ct_eq(hash.as_bytes()))
            && d.session == f.session
            && d.workspace == f.workspace
    }) else {
        return reply(403, "{}");
    };
    if read {
        return reply(200, f.state.clone());
    }
    let name = d.name.clone();
    let Some(v) = proposal else {
        return reply(404, "{}");
    };
    let text = v["prompt"].as_str().unwrap_or("").trim();
    let id = v["id"].as_str().unwrap_or("");
    if v["version"] != 1
        || text.is_empty()
        || text.starts_with(['/', '!'])
        || text.contains(|c: char| c.is_control() && c != '\n')
        || id.len() != 32
        || !id.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return reply(400, "{}");
    }
    if f.pending.is_some() || f.seen.iter().any(|i| i == id) {
        return reply(409, "{}");
    }
    if f.seen.len() == 256 {
        f.seen.pop_front();
    }
    f.seen.push_back(id.into());
    f.pending = Some(Proposal {
        name,
        session: f.session.clone(),
        prompt: text.into(),
    });
    reply(202, r#"{"status":"awaiting_host"}"#)
}
impl App {
    pub(super) fn remote_tick(&mut self) -> bool {
        let Some((_, feed)) = &self.remote.listener else {
            return false;
        };
        let Ok(mut f) = feed.lock() else { return false };
        let changed =
            f.session != self.session_id || f.workspace != digest(&self.cwd.to_string_lossy());
        if changed {
            f.session = self.session_id.clone();
            f.workspace = digest(&self.cwd.to_string_lossy());
            self.remote.pending = None;
            f.pending = None;
        }
        let revision = (
            self.next_message_id,
            self.streaming_revision,
            self.history.len(),
            self.is_loading,
        );
        if changed || self.remote.revision != Some(revision) {
            self.remote.revision = Some(revision);
            let mut rows = Vec::new();
            for m in self
                .messages
                .iter()
                .rev()
                .filter(|m| matches!(m.role, MessageRole::Assistant | MessageRole::User))
                .take(12)
            {
                let text =
                    render::details::sanitize(&m.text.chars().take(2048).collect::<String>());
                rows.push(json!({"role":if m.role==MessageRole::User{"user"}else{"assistant"},"text":text}));
            }
            rows.reverse();
            f.state=Bytes::from(json!({"version":1,"session":self.session_id,"model":self.model,"running":self.is_loading,"messages":rows,"stream":render::details::sanitize(&self.streaming.chars().take(4096).collect::<String>())}).to_string());
        }
        if self.remote.pending.is_none()
            && let Some(p) = f.pending.take()
        {
            self.status = format!("{} proposed a prompt. Review with /remote pending", p.name);
            self.remote.pending = Some(p);
            return true;
        }
        false
    }
    pub(super) fn remote_command(&mut self, arg: &str) {
        if std::env::var_os("EXOFLOW_BOOTSTRAP_STDIN").is_some() {
            self.push_info("The Ubuntu runtime accepts only local app connections.".to_owned());
            return;
        }
        let (verb, value) = arg.trim().split_once(' ').unwrap_or((arg.trim(), ""));
        let result = match verb {
            "on" => self.remote.start(
                if value.is_empty() {
                    HOST.into()
                } else {
                    value.into()
                },
                true,
            ),
            "off" => self.remote.disable(),
            "pair" => self.remote.pair(value, &self.session_id, &self.cwd),
            "revoke" => self.remote.revoke(value),
            "accept" if !self.is_loading => {
                if let Some(p) = self.remote.pending.take()
                    && p.session == self.session_id
                {
                    self.plan_mode = true;
                    self.submit(p.prompt);
                }
                return;
            }
            "deny" => {
                self.remote.pending = None;
                return;
            }
            "pending" => {
                if let Some(p) = &self.remote.pending {
                    self.push_info(format!(
                        "{} asks\n{}\n/remote accept (Plan mode) or /remote deny",
                        p.name, p.prompt
                    ))
                }
                return;
            }
            _ => {
                let names = self
                    .remote
                    .devices()
                    .iter()
                    .map(|d| format!("{} · {}", d.name, d.session))
                    .collect::<Vec<_>>()
                    .join("\n");
                self.push_info(format!(
                    "{}\n{names}\n/remote on [IP:port] · pair NAME · revoke NAME · pending · off",
                    self.remote.status
                ));
                return;
            }
        };
        if let Err(e) = result {
            self.push_error(e.to_string());
            return;
        }
        if verb == "pair"
            && let Some(token) = self.remote.paired.take()
        {
            copy_to_clipboard(&token);
            self.push_info("Pair token sent to the host clipboard. Keep it private and clear the clipboard after pairing.".into());
        } else {
            self.push_info(self.remote.status.clone())
        }
    }
}
