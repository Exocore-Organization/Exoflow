use super::{atomic_write, config_dir, custom_root, home_dir};
use sha2::{Digest, Sha256};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

pub const ANDROID_SHARED: &str = "/storage/emulated/0/exocore/exoFlow";

/// Secrets, settings and executable configuration always stay under config_dir().
pub fn data_dir() -> PathBuf {
    #[cfg(target_os = "android")]
    if custom_root().is_none() {
        static SHARED: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        return SHARED
            .get_or_init(|| {
                let path = PathBuf::from(ANDROID_SHARED);
                if probe(&path).is_ok() {
                    path
                } else {
                    config_dir()
                }
            })
            .clone();
    }
    config_dir()
}
/// Validate every existing component before creating any children. Stop at the
/// account's home (or Android mount), since the OS can redirect its ancestors.
pub fn valid_storage_path(dir: &Path) -> bool {
    if dir
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return false;
    }
    let home = home_dir();
    for part in dir.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        match fs::symlink_metadata(part) {
            Ok(m) => {
                if !m.is_dir() {
                    return false;
                }
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if m.file_attributes() & 0x400 != 0 {
                        return false;
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(_) => return false,
        }
        if part == home || (cfg!(target_os = "android") && part == Path::new("/storage/emulated/0"))
        {
            break;
        }
    }
    true
}

pub fn private_dir(dir: &Path) -> io::Result<()> {
    if !valid_storage_path(dir) {
        return Err(io::Error::other("Unsafe storage directory"));
    }
    if !dir.exists() {
        let mut opts = fs::DirBuilder::new();
        opts.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            opts.mode(0o700);
        }
        opts.create(dir)?;
    }
    if !fs::symlink_metadata(dir)?.is_dir() || !valid_storage_path(dir) {
        return Err(io::Error::other("Unsafe storage directory"));
    }
    Ok(())
}
#[cfg(any(target_os = "android", test))]
fn probe(path: &Path) -> io::Result<()> {
    private_dir(path)?;
    let file = path.join(format!(".storage-probe-{}", std::process::id()));
    let handle = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file)?;
    drop(handle);
    fs::remove_file(file)
}

/// Identical folder names in different workspaces must not share private memory.
pub fn project_dir(cwd: &Path) -> PathBuf {
    let root = cwd.canonicalize().unwrap_or_else(|_| cwd.to_owned());
    let key = Sha256::digest(root.as_os_str().as_encoded_bytes());
    data_dir()
        .join("projects")
        .join(key.iter().map(|b| format!("{b:02x}")).collect::<String>())
}
pub fn project_skills(cwd: &Path) -> PathBuf {
    let dir = project_dir(cwd);
    config_dir()
        .join("projects")
        .join(dir.file_name().expect("workspace key"))
        .join("skills")
}
pub fn previous_dirs() -> Vec<PathBuf> {
    if custom_root().is_some() || config_dir().join(".reset-v1").exists() {
        return vec![];
    }
    let home = home_dir();
    let mut roots = vec![];
    if let Some(xdg) = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        roots.extend([xdg.join("exocore/exoflow"), xdg.join("exoflow")]);
    }
    roots.extend([
        home.join(".local/share/exocore/exoflow"),
        home.join("exoflow"),
        home.join(".exocode"),
        home.join(".local/share/exoflow"),
    ]);
    roots.retain(|path| {
        path != &config_dir()
            && path != &data_dir()
            && valid_storage_path(path)
            && fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
    });
    roots.dedup();
    roots
}

fn import_file(src: &Path, dst: &Path) -> io::Result<()> {
    use std::io::Read;
    const MAX: u64 = 4 * 1024 * 1024;
    if fs::symlink_metadata(dst).is_ok()
        || !fs::symlink_metadata(src).is_ok_and(|m| m.is_file() && m.len() <= MAX)
    {
        return Ok(());
    }
    let mut bytes = Vec::new();
    fs::File::open(src)?.take(MAX + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX
        || (src.extension().is_some_and(|e| e == "json")
            && serde_json::from_slice::<serde_json::Value>(&bytes).is_err())
    {
        return Ok(());
    }
    atomic_write(dst, &bytes)
}

fn import_data(src: &Path, dst: &Path) -> io::Result<()> {
    if src == dst
        || !valid_storage_path(src)
        || !fs::symlink_metadata(src).is_ok_and(|m| m.is_dir())
    {
        return Ok(());
    }
    for name in ["prompt-history.json", "prompt-history.bak"] {
        import_file(&src.join(name), &dst.join(name))?;
    }
    for (dir, extensions) in [
        ("memory", &["md"][..]),
        ("sessions", &["json", "bak"][..]),
        ("exports", &["json"][..]),
        ("checkpoints", &["json"][..]),
        ("tasks", &["json"][..]),
        ("summaries", &["json", "md"][..]),
    ] {
        let old = src.join(dir);
        if !fs::symlink_metadata(&old).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        for item in fs::read_dir(old)? {
            let item = item?;
            if !item.file_type()?.is_file() {
                continue;
            }
            let path = item.path();
            if path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|s| extensions.contains(&s))
            {
                import_file(&path, &dst.join(dir).join(item.file_name()))?;
            }
        }
    }
    let projects = src.join("projects");
    if fs::symlink_metadata(&projects).is_ok_and(|m| m.is_dir()) {
        for item in fs::read_dir(&projects)?.flatten() {
            let key = item.file_name();
            if item.file_type()?.is_dir()
                && key
                    .to_str()
                    .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                import_file(
                    &item.path().join("memory.md"),
                    &dst.join("projects").join(key).join("memory.md"),
                )?;
            }
        }
    }
    Ok(())
}

// Reset markers exclude historical imports. New fallback sessions created
// after resetting both active stores still need to follow a permission grant.
#[cfg(any(target_os = "android", test))]
fn import_fallback(private: &Path, shared: &Path, legacy: &Path) -> io::Result<()> {
    let shared_reset = shared.join(".reset-v1").exists();
    let private_reset = private.join(".reset-v1").exists();
    if !shared_reset || private_reset {
        import_data(private, shared)?;
    }
    if !shared_reset && !private_reset {
        import_data(legacy, shared)?;
    }
    Ok(())
}

pub fn migrate_legacy_config_dir() -> io::Result<()> {
    let private = config_dir();
    private_dir(&private)?;
    let data = data_dir();
    private_dir(&data)?;
    #[cfg(target_os = "android")]
    if private != data {
        import_fallback(&private, &data, Path::new("/storage/emulated/0/exoflow"))?;
    }
    if custom_root().is_some()
        || private.join(".storage-v2").exists()
        || private.join(".reset-v1").exists()
    {
        return Ok(());
    }
    for src in previous_dirs() {
        if src.join(".reset-v1").exists() {
            break;
        }
        for key in ["username.json", "settings.json", "providers.json"] {
            import_file(&src.join(key), &private.join(key))?;
        }
        import_data(&src, &data)?;
    }
    atomic_write(&private.join(".storage-v2"), b"2")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_fallback_recovers_new_sessions_after_reset() {
        let d = std::env::temp_dir().join(format!("exo-after-reset-{}", std::process::id()));
        let private = d.join("private");
        let shared = d.join("public");
        let legacy = d.join("legacy");
        for dir in [&private, &legacy, &shared] {
            private_dir(&dir.join("sessions")).unwrap();
        }
        fs::write(private.join("sessions/new.json"), "{}").unwrap();
        fs::write(private.join("settings.json"), "{}").unwrap();
        fs::write(legacy.join("sessions/stale.json"), "{}").unwrap();
        fs::write(private.join(".reset-v1"), "1").unwrap();
        fs::write(shared.join(".reset-v1"), "1").unwrap();
        import_fallback(&private, &shared, &legacy).unwrap();
        assert!(shared.join("sessions/new.json").exists());
        assert!(!shared.join("sessions/stale.json").exists());
        assert!(!shared.join("settings.json").exists());
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn imports_without_overwriting_or_exposing_secrets() {
        let base = std::env::temp_dir().join(format!("exoflow-move-{}", std::process::id()));
        let src = base.join("old");
        let dst = base.join("new");
        private_dir(&src.join("memory")).unwrap();
        probe(&dst).unwrap();
        fs::write(src.join("settings.json"), "{}").unwrap();
        fs::write(src.join("memory/user.md"), "hello").unwrap();
        fs::write(src.join("prompt-history.json"), "[]").unwrap();
        fs::write(dst.join("prompt-history.json"), "[1]").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(src.join("settings.json"), src.join("memory/link.md")).unwrap();
        import_data(&src, &dst).unwrap();
        assert_eq!(
            fs::read_to_string(dst.join("prompt-history.json")).unwrap(),
            "[1]"
        );
        assert_eq!(
            fs::read_to_string(dst.join("memory/user.md")).unwrap(),
            "hello"
        );
        assert!(!dst.join("settings.json").exists() && !dst.join("memory/link.md").exists());
        assert_ne!(
            project_dir(&base.join("a/code")),
            project_dir(&base.join("b/code"))
        );
        fs::remove_dir_all(base).unwrap();
    }
}
