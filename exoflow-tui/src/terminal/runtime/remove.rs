//! Local workspace trash. Only an explicit GUI action can move a listed file.
//! The model and the paired-device prompt channel have no removal operation.
use super::{Driver, session, snapshot};
use exoflow_sdk::config::{private_dir, valid_storage_path};
use serde_json::{Value, json};
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

pub(super) struct Removed {
    root: PathBuf,
    relative: PathBuf,
    saved: PathBuf,
    token: String,
    fingerprint: String,
}

const CHANGED: &str = "File changed or unavailable. Refresh the workspace and review it again.";

fn fingerprint(m: &fs::Metadata) -> Option<String> {
    if !m.is_file() {
        return None;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return None;
        }
    }
    let modified = m
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    #[cfg(unix)]
    let identity = {
        use std::os::unix::fs::MetadataExt;
        (m.dev(), m.ino())
    };
    #[cfg(not(unix))]
    let identity = (0u64, 0u64);
    Some(format!(
        "{:x}-{:x}-{:x}-{modified:x}",
        identity.0,
        identity.1,
        m.len()
    ))
}

pub(super) fn stamp(path: &Path) -> Option<String> {
    fingerprint(&path.symlink_metadata().ok()?)
}

// Pin both parent directories. A concurrent symlink swap must never redirect
// the move, including an undo after a project subdirectory has been replaced.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn move_new(from: &Path, to: &Path, expected: &str) -> io::Result<()> {
    use nix::{
        fcntl::{OFlag, RenameFlags, open, openat, renameat2},
        sys::stat::Mode,
    };
    fn parent(file: &Path) -> io::Result<std::os::fd::OwnedFd> {
        let flags = OFlag::O_CLOEXEC | OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_PATH;
        let mut fd = open("/", flags, Mode::empty())?;
        for part in file
            .parent()
            .unwrap()
            .strip_prefix("/")
            .map_err(io::Error::other)?
            .components()
        {
            let Component::Normal(name) = part else {
                return Err(io::Error::other(CHANGED));
            };
            fd = openat(&fd, name, flags, Mode::empty())?;
        }
        Ok(fd)
    }
    let src = parent(from)?;
    let dst = parent(to)?;
    let file = from.file_name().unwrap();
    let handle = fs::File::from(openat(
        &src,
        file,
        OFlag::O_CLOEXEC | OFlag::O_NOFOLLOW | OFlag::O_PATH,
        Mode::empty(),
    )?);
    if fingerprint(&handle.metadata()?).as_deref() != Some(expected) {
        return Err(io::Error::other(CHANGED));
    }
    renameat2(
        src,
        file,
        dst,
        to.file_name().unwrap(),
        RenameFlags::RENAME_NOREPLACE,
    )?;
    Ok(())
}

// hard_link fails on an existing destination, including dangling links.
// Unsupported filesystems leave the original untouched.
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn move_new(from: &Path, to: &Path, expected: &str) -> io::Result<()> {
    if !valid_storage_path(from.parent().unwrap())
        || !valid_storage_path(to.parent().unwrap())
        || stamp(from).as_deref() != Some(expected)
    {
        return Err(io::Error::other(CHANGED));
    }
    fs::hard_link(from, to)?;
    if stamp(from).as_deref() != Some(expected) || stamp(to).as_deref() != Some(expected) {
        return Err(io::Error::other(CHANGED));
    }
    fs::remove_file(from)
}

fn trash(root: &Path, folder: &Path, bin: &Path, msg: &Value) -> Result<Removed, String> {
    if msg["confirmed"] != true {
        return Err("Confirm the file removal first.".into());
    }
    let raw = msg["path"].as_str().ok_or(CHANGED)?;
    let relative = Path::new(raw);
    let filename = relative.file_name().ok_or(CHANGED)?;
    if !relative
        .components()
        .all(|v| matches!(v, Component::Normal(_)))
        || raw.contains(':')
    {
        return Err(CHANGED.into());
    }
    let fingerprint = msg["stamp"].as_str().ok_or(CHANGED)?.to_owned();
    let from = snapshot::checked_path(root, relative)?;
    snapshot::invalidate_files();
    if !snapshot::files(root, folder)
        .1
        .iter()
        .any(|v| v["path"] == raw && v["dir"] == false && v["stamp"] == fingerprint)
        || stamp(&from).as_deref() != Some(&fingerprint)
    {
        return Err(CHANGED.into());
    }
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| "Could not reserve trash storage.")?;
    let token = hex::encode(random);
    private_dir(bin).map_err(|_| "Trash directory unavailable.")?;
    let directory = bin.join(&token);
    fs::create_dir(&directory).map_err(|_| "Cannot create a recovery folder.")?;
    let saved = directory.join(filename);
    if let Err(e) = move_new(&from, &saved, &fingerprint) {
        let _ = fs::remove_dir(directory);
        return Err(if e.kind() == io::ErrorKind::CrossesDevices {
            "Trash is on another filesystem. The original file is unchanged."
        } else {
            "Could not move this file to trash. Refresh and try again."
        }
        .into());
    }
    Ok(Removed {
        root: root.to_owned(),
        relative: relative.to_owned(),
        saved,
        token,
        fingerprint,
    })
}

impl Removed {
    fn restore(&self, root: &Path, msg: &Value) -> Result<(), String> {
        if root != self.root || msg["token"] != self.token {
            return Err("This Undo is no longer available.".into());
        }
        let target = snapshot::checked_path(root, &self.relative)?;
        let directory = self.saved.parent().unwrap();
        if !valid_storage_path(directory)
            || stamp(&self.saved).as_deref() != Some(&self.fingerprint)
        {
            return Err("The file in trash changed or is unavailable.".into());
        }
        move_new(&self.saved, &target, &self.fingerprint).map_err(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists {
                "A file already exists at the original path. Move it before restoring."
            } else {
                "Cannot restore the file. Check the original directory."
            }
        })?;
        let _ = fs::remove_dir(directory);
        Ok(())
    }
}

impl Driver {
    pub(super) fn trash_status(&self, state: &mut Value) {
        if let Some(file) = &self.trash
            && self.app.cwd.canonicalize().ok().as_ref() == Some(&file.root)
        {
            state["removedFile"] = json!({"path":file.relative,"token":file.token});
        }
    }
    pub(super) fn change_file(&mut self, msg: &Value) -> Result<(), String> {
        let a = &self.app;
        if self.modal()
            || a.is_loading
            || !a.queued.is_empty()
            || a.side.active()
            || a.jobs.running() > 0
        {
            return Err("Finish active work before changing workspace files.".into());
        }
        if a.read_only() {
            return Err("Workspace files are read-only in the current mode.".into());
        }
        if msg["session"] != a.session_id || msg["workspace"].as_str() != a.cwd.to_str() {
            return Err("The workspace or conversation changed. Review the file again.".into());
        }
        let root = a.cwd.canonicalize().map_err(|_| "Workspace unavailable.")?;
        if msg["op"] == "trash_file" {
            self.trash = Some(trash(
                &root,
                &self.folder,
                &session::data_dir().join("trash"),
                msg,
            )?);
        } else {
            self.trash
                .as_ref()
                .ok_or("Nothing to undo.")?
                .restore(&root, msg)?;
            self.trash = None;
        }
        snapshot::invalidate_files();
        self.app.refresh_counts();
        self.app.render_cache.invalidate_file_suggestions();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_confirmed_visible_regular_files_move_and_undo_never_replaces() {
        let tmp = std::env::temp_dir().join(format!("exo-trash-{}", session::create_id()));
        let root = tmp.join("workspace");
        let bin = tmp.join("trash");
        fs::create_dir_all(root.join("src")).unwrap();
        let root = root.canonicalize().unwrap();
        let file = root.join("src/notes.md");
        fs::write(&file, "Hello").unwrap();
        fs::write(tmp.join("outside"), "private").unwrap();
        fs::write(root.join(".env"), "private").unwrap();
        let folder = Path::new("src");
        let mut msg = json!({"path":"src/notes.md","stamp":stamp(&file)});
        assert!(trash(&root, folder, &bin, &msg).is_err());
        msg["confirmed"] = json!(true);
        assert!(trash(&root, Path::new("."), &bin, &msg).is_err());
        fs::write(&file, "Changed").unwrap();
        assert!(trash(&root, folder, &bin, &msg).is_err());
        for p in ["", "src", ".", "../outside", ".env", "src/../src/notes.md"] {
            let bad = json!({"path":p,"confirmed":true,"stamp":stamp(&root.join(p))});
            assert!(trash(&root, Path::new("."), &bin, &bad).is_err());
        }
        assert!(file.exists() && tmp.join("outside").exists() && root.join(".env").exists());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(tmp.join("outside"), root.join("src/link")).unwrap();
            let bad =
                json!({"path":"src/link","confirmed":true,"stamp":stamp(&tmp.join("outside"))});
            assert!(trash(&root, folder, &bin, &bad).is_err());
        }
        msg["stamp"] = json!(stamp(&file));
        let removed = trash(&root, folder, &bin, &msg).unwrap();
        assert!(!file.exists());
        assert_eq!(fs::read_to_string(&removed.saved).unwrap(), "Changed");
        assert!(removed.restore(&root, &json!({"token":"stale"})).is_err());
        let undo = json!({"token":removed.token});
        fs::write(&file, "New").unwrap();
        assert!(removed.restore(&root, &undo).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "New");
        fs::remove_file(&file).unwrap();
        #[cfg(unix)]
        {
            fs::rename(root.join("src"), root.join("moved")).unwrap();
            std::os::unix::fs::symlink(&tmp, root.join("src")).unwrap();
            assert!(removed.restore(&root, &undo).is_err());
            assert!(!tmp.join("notes.md").exists());
            fs::remove_file(root.join("src")).unwrap();
            fs::rename(root.join("moved"), root.join("src")).unwrap();
        }
        removed.restore(&root, &undo).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "Changed");
        fs::remove_dir_all(tmp).unwrap();
    }
}
