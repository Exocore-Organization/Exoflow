//! ExoFlow's update boundary. GitHub metadata locates releases. Only a
//! locally pinned signing key can authorize bytes for installation.
// Share the GUI’s existing HTTP and signature providers on mobile.
#[cfg(all(feature = "native-client", not(feature = "terminal")))]
extern crate reqwest_client as reqwest;
#[cfg(all(feature = "native-client", not(feature = "terminal")))]
extern crate ring as aws_lc_rs;
mod delta;
pub mod manifest;
mod network;
mod stage;
#[cfg(any(feature = "release-tools", test))]
pub mod tools;
use manifest::{MAX_MANIFEST, Manifest, Target, matches_file, version};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const PUBLIC_KEY: Option<&str> = option_env!("EXOFLOW_RELEASE_PUBLIC_KEY");

pub(crate) fn require(ok: bool, message: impl Into<String>) -> Result<()> {
    if !ok {
        return Err(message.into().into());
    }
    Ok(())
}

fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut temp = NamedTempFile::new_in(path.parent().ok_or("Missing update directory")?)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}
fn read_bounded(path: &Path, max: u64) -> Result<Vec<u8>> {
    let meta = path.symlink_metadata()?;
    require(
        meta.is_file() && meta.len() <= max,
        "Invalid update metadata file",
    )?;
    let mut data = Vec::new();
    File::open(path)?.take(max + 1).read_to_end(&mut data)?;
    require(data.len() as u64 <= max, "Oversized update metadata")?;
    Ok(data)
}

#[derive(Clone, Debug)]
pub struct Offer {
    pub installed: String,
    pub package_hash: String,
    pub available: String,
    pub notes: String,
    pub download: u64,
    pub full: u64,
    pub delta: bool,
}
#[derive(Clone, Debug)]
pub struct Status {
    pub message: String,
    pub offer: Option<Offer>,
    pub busy: bool,
    pub done: u64,
    pub total: u64,
    pub ready: Option<PathBuf>,
    pub beta: bool,
    pub interval_hours: u64,
    pub automatic: bool,
}

#[derive(Serialize, Deserialize, Default)]
struct Preferences {
    #[serde(default)]
    automatic: bool,
    beta: bool,
    interval_hours: u64,
}
impl Preferences {
    fn load(dir: &Path) -> Self {
        let mut p = read_bounded(&dir.join("preferences.json"), 1024)
            .ok()
            .and_then(|s| serde_json::from_slice::<Self>(&s).ok())
            .unwrap_or_default();
        if !(1..=168).contains(&p.interval_hours) {
            p.interval_hours = 12;
        }
        p
    }
}

type Installer = fn(&Path) -> std::result::Result<(), String>;
#[derive(Clone, Default)]
struct Android {
    apk: Option<PathBuf>,
    install: Option<Installer>,
}
struct State {
    status: Status,
    next: Instant,
    last: Option<Instant>,
    retries: u32,
    android: Android,
    later: Option<String>,
    installed: bool,
}
struct Inner {
    dir: PathBuf,
    shared: Mutex<State>,
    cancelled: AtomicBool,
}
impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn active(&self) -> Result<()> {
        require(
            !self.cancelled.load(Ordering::Acquire),
            "Update cancelled. Download again to resume.",
        )
    }
    fn progress(&self, step: &str, done: u64, total: u64) {
        let mut state = self.state();
        state.status.message = step.to_owned();
        state.status.done = done;
        state.status.total = total;
    }
    fn begin(&self) -> bool {
        let mut s = self.state();
        if s.status.busy {
            return false;
        }
        self.cancelled.store(false, Ordering::Release);
        s.status.busy = true;
        s.status.message = "Checking for updates…".to_owned();
        s.status.done = 0;
        s.status.total = 0;
        true
    }
    fn finish(&self, result: Result<String>) {
        let mut s = self.state();
        s.status.busy = false;
        let now = Instant::now();
        s.last = Some(now);
        let delay = match result {
            Ok(message) => {
                s.retries = 0;
                s.status.message = message;
                Duration::from_secs(s.status.interval_hours * 3600)
            }
            Err(e) => {
                s.status.message = report_error(&*e);
                let retry = Duration::from_secs(60 << s.retries.min(6));
                s.retries += 1;
                retry.min(Duration::from_secs(s.status.interval_hours * 3600))
            }
        };
        s.next = now + delay;
    }
    fn persist_settings(&self, action: &str) -> Result<String> {
        let mut s = self.state();
        let mut prefs = Preferences {
            automatic: s.status.automatic,
            beta: s.status.beta,
            interval_hours: s.status.interval_hours,
        };
        match action {
            "enable-auto" => {
                prefs.automatic = true;
                prefs.interval_hours = 24;
            }
            "disable-auto" => prefs.automatic = false,
            "beta" | "stable" => prefs.beta = action == "beta",
            _ => {
                let h = action
                    .strip_prefix("interval ")
                    .ok_or("Unknown preference")?
                    .parse()?;
                require(
                    (1..=168).contains(&h),
                    "Use an interval between 1 and 168 hours",
                )?;
                prefs.interval_hours = h;
            }
        }
        atomic(
            &self.dir.join("preferences.json"),
            &serde_json::to_vec(&prefs)?,
        )?;
        s.status.automatic = prefs.automatic;
        if matches!(action, "enable-auto" | "disable-auto") {
            s.status.interval_hours = prefs.interval_hours;
            return Ok(if prefs.automatic {
                "Daily checks enabled"
            } else {
                "Automatic checks off"
            }
            .to_owned());
        }
        s.status.beta = prefs.beta;
        s.status.interval_hours = prefs.interval_hours;
        s.status.offer = None;
        s.status.ready = None;
        s.later = None;
        Ok(format!(
            "{} channel · checks every {} hours",
            if prefs.beta { "Beta" } else { "Stable" },
            prefs.interval_hours
        ))
    }
    // Bind the user's approval to the exact signed release and download size.
    async fn apply(&self, approved: &Offer) -> Result<String> {
        let _lock = stage::lock(&self.dir)?;
        let install = stage::Installation::detect(&self.dir, self.state().android.clone())?;
        let key = PUBLIC_KEY.ok_or("No release signing key configured in this build")?;
        let current = version(CURRENT)?;
        let next = version(&approved.available)?;
        require(
            next > current && (next.pre.is_empty() || self.state().status.beta),
            "Release channel or version changed",
        )?;
        let bytes = read_bounded(&install.signed, MAX_MANIFEST)?;
        let record = Manifest::from_release(&bytes, &install.target, &next, &current, key)?;
        require(
            record.package.sha256 == approved.package_hash,
            "Package changed. Check again.",
        )?;
        let path = self.dir.join(install.target.asset_name(&record.version));
        if !matches_file(&path, record.package.size, &record.package.sha256) {
            // Bind the transfer to the approved delta. If the base changes,
            // never silently switch to a larger download.
            let selected = if approved.delta {
                Some(
                    install
                        .patch(&record)
                        .ok_or("Base changed. Check again or choose the full package.")?,
                )
            } else {
                None
            };
            let cost = selected.map_or(record.package.size, |d| d.patch.size);
            require(cost == approved.download, "Package changed. Check again.")?;
            let http = network::client()?;
            install.stage(self, &http, &record, &path, selected).await?;
            self.state().status.ready = Some(path.clone());
        }
        self.active()?;
        self.progress("Opening installer…", 0, 0);
        let (message, installed) = install.handoff(&record, &path)?;
        self.state().installed = installed;
        Ok(message)
    }

    async fn run(&self, action: &str) -> Result<String> {
        let _lock = stage::lock(&self.dir)?;
        if matches!(action, "beta" | "stable" | "enable-auto" | "disable-auto")
            || action.starts_with("interval ")
        {
            return self.persist_settings(action);
        }
        let android = self.state().android.clone();
        let install = stage::Installation::detect(&self.dir, android)?;
        let installed = version(CURRENT)?;
        if action == "status" || action == "install" {
            let cached = read_bounded(&install.signed, MAX_MANIFEST);
            if action == "status" && cached.is_err() {
                return Ok(format!(
                    "ExoFlow v{CURRENT} · {} · no verified update cached",
                    install.target.name()
                ));
            }
            let key = PUBLIC_KEY.ok_or("No release signing key configured in this build")?;
            let record = Manifest::parse(&cached?, key)?;
            let next = version(&record.version)?;
            record.validate(&install.target, &next)?;
            require(next > installed, "Cached release is installed or older")?;
            require(
                self.state().status.beta || next.pre.is_empty(),
                "Beta channel is disabled",
            )?;
            let path = self.offer(&install, &record, String::new(), true);
            if action == "install" {
                self.active()?;
                let (message, installed) = install.handoff(&record, &path)?;
                self.state().installed = installed;
                return Ok(message);
            }
            return Ok(self.description());
        }
        require(
            matches!(action, "check" | "auto" | "download" | "full"),
            "Use check, status, download, full, install, stable, beta, interval HOURS or cancel",
        )?;
        let http = network::client()?;
        let beta = self.state().status.beta;
        let Some((v, release)) = network::query(&http, &self.dir, beta).await? else {
            return Err("No matching published SemVer releases".into());
        };
        self.active()?;
        if v <= installed {
            let mut s = self.state();
            s.status.offer = None;
            s.status.ready = None;
            return Ok(format!(
                "ExoFlow v{CURRENT} is current on the selected channel"
            ));
        }
        let key = PUBLIC_KEY.ok_or_else(|| {
            format!(
                "Release v{v} found. This build has no pinned release key, so updates are disabled."
            )
        })?;
        let envelope = network::manifest(&http, &release, &install.target, &v).await?;
        let manifest = Manifest::from_release(&envelope, &install.target, &v, &installed, key)?;
        release.check_assets(&manifest)?;
        if action == "auto" && self.state().later.as_deref() == Some(&manifest.version) {
            return Ok(format!("Release v{v} deferred. Check manually to open it."));
        }
        atomic(&install.signed, &envelope)?;
        let path = self.offer(&install, &manifest, release.notes(), action == "full");
        if matches!(action, "download" | "full") && self.state().status.ready.is_none() {
            let selected = if action == "full" {
                None
            } else {
                install.patch(&manifest)
            };
            install
                .stage(self, &http, &manifest, &path, selected)
                .await?;
            self.state().status.ready = Some(path);
        }
        Ok(self.description())
    }
    fn description(&self) -> String {
        let s = self.state();
        let Some(offer) = &s.status.offer else {
            return s.status.message.clone();
        };
        if let Some(path) = &s.status.ready {
            return format!("Ready to install v{} · {}", offer.available, path.display());
        }
        format!(
            "Official update v{} → v{} · {} · {} bytes · {} bytes saved",
            offer.installed,
            offer.available,
            if offer.delta { "delta" } else { "full package" },
            offer.download,
            offer.full - offer.download
        )
    }
    fn offer(
        &self,
        install: &stage::Installation,
        m: &Manifest,
        notes: String,
        full: bool,
    ) -> PathBuf {
        let path = self.dir.join(install.target.asset_name(&m.version));
        let ready = matches_file(&path, m.package.size, &m.package.sha256);
        let d = if full || ready {
            None
        } else {
            install.patch(m)
        };
        let mut s = self.state();
        s.status.ready = ready.then(|| path.clone());
        s.status.offer = Some(Offer {
            installed: CURRENT.into(),
            package_hash: m.package.sha256.clone(),
            available: m.version.clone(),
            notes,
            full: m.package.size,
            download: d.map_or(m.package.size, |d| d.patch.size),
            delta: d.is_some(),
        });
        path
    }
}
fn report_error(e: &(dyn std::error::Error + Send + Sync + 'static)) -> String {
    if let Some(err) = e.downcast_ref::<reqwest::Error>() {
        return if err.is_timeout() {
            "GitHub request timed out"
        } else {
            "Cannot reach the official GitHub release service"
        }
        .into();
    }
    e.to_string()
        .chars()
        .filter(|c| !c.is_control())
        .take(512)
        .collect()
}
pub struct Controller(Arc<Inner>);
impl Controller {
    pub fn new(config_dir: PathBuf) -> Self {
        let dir = config_dir.join("updates");
        let prefs = Preferences::load(&dir);
        let status = Status {
            message: format!("ExoFlow v{CURRENT}"),
            offer: None,
            busy: false,
            done: 0,
            total: 0,
            ready: None,
            beta: prefs.beta,
            automatic: prefs.automatic,
            interval_hours: prefs.interval_hours,
        };
        Self(Arc::new(Inner {
            dir,
            shared: Mutex::new(State {
                status,
                next: Instant::now(),
                last: None,
                retries: 0,
                android: Android::default(),
                later: None,
                installed: false,
            }),
            cancelled: AtomicBool::new(false),
        }))
    }
    /// The GUI checks at launch unless the user disabled checks.
    pub fn for_app(config_dir: PathBuf) -> Self {
        let c = Self::new(config_dir);
        if !c.0.dir.join("preferences.json").exists() {
            let mut s = c.0.state();
            s.status.automatic = true;
            s.status.interval_hours = 24;
        }
        c
    }
    pub fn installed(&self) -> bool {
        self.0.state().installed
    }
    pub fn android(&self, apk: Option<PathBuf>, install: Installer) {
        self.0.state().android = Android {
            apk,
            install: Some(install),
        };
    }
    /// Observe state without triggering a network request.
    pub fn snapshot(&self) -> Status {
        self.0.state().status.clone()
    }
    /// Only the app uses this schedule. Terminal policy is independent.
    pub fn poll_automatic(&self) {
        let due = {
            let s = self.0.state();
            s.status.automatic && !s.status.busy && Instant::now() >= s.next
        };
        if due {
            self.command("auto");
        }
    }
    pub fn automatic(&self) -> bool {
        self.0.state().status.automatic
    }
    pub fn poll(&self) -> Status {
        let due = Instant::now() >= self.0.state().next;
        if due {
            self.command("auto");
        }
        self.0.state().status.clone()
    }
    pub fn resume(&self) {
        let s = self.0.state();
        let due = Instant::now() >= s.next
            || (s.retries == 0
                && s.last
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(900)));
        drop(s);
        if due {
            self.command("auto");
        }
    }
    pub fn apply_offer(&self, offer: &Offer) {
        self.start("apply", Some(offer.clone()));
    }
    pub fn command(&self, action: &str) {
        self.start(action, None);
    }
    fn start(&self, action: &str, approval: Option<Offer>) {
        if action == "cancel" {
            self.0.cancelled.store(true, Ordering::Release);
            return;
        }
        if action == "later" {
            let mut state = self.0.state();
            state.later = state.status.offer.take().map(|o| o.available);
            return;
        }
        if !self.0.begin() {
            return;
        }
        let inner = self.0.clone();
        let action = action.to_owned();
        let worker = std::thread::Builder::new()
            .name("exoflow-update".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                let result = match rt {
                    Ok(rt) => rt.block_on(cancellable(&inner, &action, approval.as_ref())),
                    Err(e) => Err(e.into()),
                };
                let recheck =
                    matches!(action.as_str(), "stable" | "beta" | "enable-auto") && result.is_ok();
                inner.finish(result);
                if recheck {
                    inner.state().next = Instant::now();
                }
            });
        if let Err(e) = worker {
            self.0.finish(Err(e.into()));
        }
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        self.0.cancelled.store(true, Ordering::Release);
    }
}
async fn cancellable(inner: &Inner, action: &str, approval: Option<&Offer>) -> Result<String> {
    tokio::select! {
        result=async {match approval {Some(offer)=>inner.apply(offer).await, None=>inner.run(action).await}}=>result,
        _=async {while inner.active().is_ok(){tokio::time::sleep(Duration::from_millis(150)).await;}}=>Err("Update cancelled. Download again to resume.".into())
    }
}

pub async fn cli(config_dir: PathBuf, action: &str) -> std::result::Result<String, String> {
    static ACTIVE: Mutex<Option<std::sync::Weak<Inner>>> = Mutex::new(None);
    let c = Controller::new(config_dir);
    {
        let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(running) = active.as_ref().and_then(|s| s.upgrade()) {
            if action == "cancel" {
                running.cancelled.store(true, Ordering::Release);
                return Ok("Stopping update".into());
            }
            let state = running.state();
            return Ok(format!(
                "{} · {} / {} bytes",
                state.status.message, state.status.done, state.status.total
            ));
        }
        if action == "cancel" {
            return Ok("No active update".into());
        }
        *active = Some(Arc::downgrade(&c.0));
    }
    c.0.begin();
    cancellable(&c.0, if action.is_empty() { "check" } else { action }, None)
        .await
        .map_err(|e| report_error(&*e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use manifest::Blob;
    #[tokio::test]
    async fn gui_auto_checks_default_on_and_respect_saved_opt_out() {
        let d = tempfile::tempdir().unwrap();
        let gui = Controller::for_app(d.path().into());
        assert!(gui.automatic());
        gui.0.run("beta").await.unwrap();
        assert!(Controller::for_app(d.path().into()).automatic());
        gui.0.run("disable-auto").await.unwrap();
        let first = Controller::for_app(d.path().into());
        first.poll_automatic();
        assert!(!first.snapshot().busy);
        assert!(!first.snapshot().automatic);
        first.0.run("enable-auto").await.unwrap();
        let reloaded = Controller::new(d.path().into());
        assert!(reloaded.snapshot().automatic);
        assert_eq!(reloaded.snapshot().interval_hours, 24);
        reloaded.0.run("disable-auto").await.unwrap();
        assert!(!Controller::new(d.path().into()).snapshot().automatic);
    }
    #[test]
    fn independent_update_processes_never_write_the_same_cache() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("updates");
        let first = stage::lock(&dir).unwrap();
        assert!(stage::lock(&dir).is_err());
        drop(first);
        assert!(stage::lock(&dir).is_ok());
    }
    #[tokio::test]
    async fn settings_survive_restarts_and_cli_future_is_send() {
        fn send<T: Send>(value: T) -> T {
            value
        }
        let d = tempfile::tempdir().unwrap();
        let path = d.path().to_owned();
        send(cli(path.clone(), "beta")).await.unwrap();
        cli(path.clone(), "interval 6").await.unwrap();
        assert!(cli(path.clone(), "interval 0").await.is_err());
        let c = Controller::new(path);
        let s = c.0.state();
        assert!(s.status.beta);
        assert_eq!(s.status.interval_hours, 6);
    }
    #[test]
    fn installer_rejection_and_changed_bytes_keep_staged_and_existing_artifacts() {
        use crate::manifest::inspect;
        let root = tempfile::tempdir().unwrap();
        let original = root.path().join("existing.apk");
        let update = root.path().join("new.apk");
        std::fs::write(&original, b"existing").unwrap();
        std::fs::write(&update, b"verified").unwrap();
        let (size, sha256) = inspect(&update).unwrap();
        let package = Blob {
            size,
            sha256,
            url: "".into(),
        };
        let target = Target::new("android", "aarch64", "apk", "app").unwrap();
        let m = Manifest {
            target: target.clone(),
            package,
            deltas: vec![],
            version: "2.1.3".into(),
            schema: 1,
        };
        let refused = Android {
            apk: Some(original.clone()),
            install: Some(|_| Err("Permission denied".into())),
        };
        let install = stage::Installation::android_test(target, refused, root.path());
        assert_eq!(
            install.handoff(&m, &update).unwrap_err().to_string(),
            "Permission denied"
        );
        assert_eq!(std::fs::read(&update).unwrap(), b"verified");
        std::fs::write(&update, b"tampered").unwrap();
        assert_ne!(
            install.handoff(&m, &update).unwrap_err().to_string(),
            "Permission denied"
        );
        assert_eq!(std::fs::read(&original).unwrap(), b"existing");
    }
    #[tokio::test]
    #[ignore = "real GitHub metadata request"]
    async fn live_official_release_check() {
        let dir = tempfile::tempdir().unwrap();
        let client = network::client().unwrap();
        let (version, _) = network::query(&client, dir.path(), false)
            .await
            .unwrap()
            .unwrap();
        let (second, _) = network::query(&client, dir.path(), false)
            .await
            .unwrap()
            .unwrap();
        println!("Official stable release v{version}");
        assert_eq!(version, second);
        assert!(dir.path().join("github.json").is_file());
    }
}
