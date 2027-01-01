//! A local session can have many views but only one turn writer. The durable
//! transcript remains authoritative. A view never replays saved tool calls.
use super::*;
use std::{fs::File, time::SystemTime};

#[derive(Default)]
pub(super) struct Link {
    id: String,
    version: Option<(SystemTime, u64)>,
    owner: Option<File>,
}
fn stamp(id: &str) -> Option<(SystemTime, u64)> {
    if !session::valid_id(id) {
        return None;
    }
    let m = fs::metadata(session::session_path(id)).ok()?;
    Some((m.modified().ok()?, m.len()))
}
fn acquire(id: &str) -> Result<File, String> {
    if !session::valid_id(id) {
        return Err("Invalid session ID".into());
    }
    let dir = config_dir().join("locks");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{id}.lock"));
    if !exoflow_sdk::config::valid_storage_path(&dir)
        || fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file())
    {
        return Err("Unsafe session lock path".into());
    }
    let f = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|e| e.to_string())?;
    f.try_lock().map_err(|_| {
        "This conversation is active in another window. Wait for the current turn to finish."
            .to_owned()
    })?;
    Ok(f)
}
impl Link {
    pub(super) fn observe(&mut self, id: &str) {
        self.id = id.into();
        self.version = stamp(id);
    }
    fn changed(&self, id: &str) -> bool {
        self.id == id && stamp(id) != self.version
    }
    pub(super) fn write_guard(&self, id: &str) -> Result<Option<File>, String> {
        if self.owner.is_some() && self.id == id {
            return Ok(None);
        }
        let f = acquire(id)?;
        if self.changed(id) {
            return Err("Conversation changed in another window. Refresh before saving.".into());
        }
        Ok(Some(f))
    }
    pub(super) fn begin(&mut self, id: &str) -> Result<(), String> {
        if self.owner.is_some() {
            return Err("Agent turn already running.".into());
        }
        self.owner = self.write_guard(id)?;
        self.observe(id);
        Ok(())
    }
    pub(super) fn finish(&mut self) {
        self.owner = None;
    }
}
impl App {
    pub(super) fn sync_peers(&mut self) -> bool {
        let changed = self.remote_tick();
        if self.is_loading
            || self.picker.is_some()
            || !self.queued.is_empty()
            || !self.shared.changed(&self.session_id)
        {
            return changed;
        }
        let id = self.session_id.clone();
        // Read only a whole, committed turn. Never rehydrate partial requests.
        let Ok(_guard) = acquire(&id) else {
            return changed;
        };
        if stamp(&id).is_none() {
            self.status = "Conversation removed in another window. Use /new.".into();
            return true;
        }
        self.load_selected_session(&id);
        self.session_save_failed = false;
        true
    }
    pub(super) fn paused(&self) -> bool {
        *self.pause_tx.borrow()
    }
    pub(super) fn pause(&mut self, paused: bool) {
        if self.is_loading {
            self.pause_tx.send_replace(paused);
            self.status = if self.paused() {
                "Pausing before the next model or tool request"
            } else {
                "Resumed"
            }
            .into()
        } else {
            self.status = "No active agent turn".into()
        }
    }
}

pub(super) async fn wait_for_resume(
    pause: &mut tokio::sync::watch::Receiver<bool>,
    cancel: &CancellationToken,
) {
    while *pause.borrow_and_update() {
        tokio::select! {
            _=cancel.cancelled()=>return,
            result=pause.changed()=>if result.is_err(){return},
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_views_exclude_a_second_turn_and_recover_after_drop() {
        let id = session::create_id();
        let mut a = Link::default();
        let mut b = Link::default();
        a.begin(&id).unwrap();
        assert!(b.begin(&id).is_err());
        drop(a);
        b.begin(&id).unwrap();
        b.finish();
    }
    #[tokio::test]
    async fn pause_wakes_on_cancel_and_resume() {
        let (tx, mut rx) = tokio::sync::watch::channel(true);
        let cancel = CancellationToken::new();
        assert!(
            tokio::time::timeout(Duration::from_millis(20), wait_for_resume(&mut rx, &cancel))
                .await
                .is_err()
        );
        tx.send_replace(false);
        wait_for_resume(&mut rx, &cancel).await;
        tx.send_replace(true);
        cancel.cancel();
        wait_for_resume(&mut rx, &cancel).await;
    }
}
