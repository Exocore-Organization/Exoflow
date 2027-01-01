//! Activity and service have separate address spaces. A kernel-held lock
//! identifies a live supervisor even while the TUI is restarting.
use std::{
    fs::{self, File, TryLockError},
    io,
    path::Path,
    time::{Duration, Instant},
};

pub(super) fn acquire(root: &Path) -> io::Result<File> {
    let file = File::options()
        .create(true)
        .append(true)
        .open(root.join("engine.lock"))?;
    file.try_lock()?;
    Ok(file)
}

pub(super) fn active(root: &Path) -> bool {
    File::open(root.join("engine.lock"))
        .is_ok_and(|file| matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock)))
}

pub(super) fn publish(root: &Path, status: &str) {
    let tmp = root.join("engine.next");
    if fs::write(&tmp, status).is_ok() {
        let _ = fs::rename(tmp, root.join("engine.status"));
    }
}

pub(super) fn status(root: &Path) -> String {
    fs::read_to_string(root.join("engine.status")).unwrap_or_default()
}

#[derive(Default)]
pub(super) enum Phase {
    #[default]
    Idle,
    Starting(Instant),
    Running,
    Recovering(Instant),
}

impl Phase {
    pub(super) fn waiting(&mut self, root: &Path, now: Instant) -> bool {
        if active(root) {
            *self = Self::Running;
            return true;
        }
        if status(root).starts_with('!') {
            *self = Self::Idle;
            return false;
        }
        match self {
            Self::Running => *self = Self::Recovering(now),
            Self::Starting(t) if now.duration_since(*t) < Duration::from_secs(60) => (),
            Self::Recovering(t) if now.duration_since(*t) < Duration::from_secs(30) => (),
            _ => {
                *self = Self::Idle;
                return false;
            }
        }
        true
    }
}

#[derive(Default)]
pub(super) struct Retries {
    count: u32,
}

impl Retries {
    pub(super) fn delay(&mut self, uptime: Duration) -> Option<Duration> {
        if uptime >= Duration::from_secs(120) {
            self.count = 0;
        }
        if self.count >= 4 {
            return None;
        }
        let delay = Duration::from_secs(1 << self.count);
        self.count += 1;
        Some(delay)
    }
}
