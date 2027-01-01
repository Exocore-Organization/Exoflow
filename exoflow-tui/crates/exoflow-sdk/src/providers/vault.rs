//! A single authenticated document binds credentials to their exact provider scopes.
//! The platform protects the wrapping key where supported. Private file permissions
//! remain essential. A process running as this user may also access their keyring.
use crate::{Result, config};
use aws_lc_rs::aead::{AES_256_GCM, Aad, Nonce, RandomizedNonceKey};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
};
use zeroize::{Zeroize, Zeroizing};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

type Transform = fn(bool, &[u8]) -> io::Result<Vec<u8>>;
const PROTECTED: &[u8] = b"ExoFlow platform key v2\0";
const MAX_KEY_FILE: usize = 16 * 1024;

#[cfg(all(target_os = "android", feature = "android-native"))]
static ANDROID_KEY: std::sync::OnceLock<Transform> = std::sync::OnceLock::new();

/// Register the Android Keystore callback at process startup.
#[cfg(all(target_os = "android", feature = "android-native"))]
pub fn bind_platform_key(transform: Transform) {
    let _ = ANDROID_KEY.set(transform);
}

fn platform(existing: bool) -> io::Result<Option<Transform>> {
    #[cfg(target_os = "linux")]
    if existing || (!cfg!(test) && linux::available()) {
        return Ok(Some(linux::transform));
    }
    #[cfg(windows)]
    {
        let _ = existing;
        Ok(Some(windows::transform))
    }
    #[cfg(all(target_os = "android", feature = "android-native"))]
    {
        let _ = existing;
        ANDROID_KEY
            .get()
            .copied()
            .map(Some)
            .ok_or_else(|| io::Error::other("Android Keystore is unavailable."))
    }
    #[cfg(not(any(windows, all(target_os = "android", feature = "android-native"))))]
    if existing {
        Err(io::Error::other(
            "Open these credentials with their original platform key store.",
        ))
    } else {
        Ok(None)
    }
}

fn store_key(path: &Path, key: &[u8], transform: Transform) -> io::Result<()> {
    let handle = transform(true, key)?;
    if handle.is_empty() || PROTECTED.len() + handle.len() > MAX_KEY_FILE {
        return Err(invalid(()));
    }
    // Verify the platform write before replacing an earlier owner-only file.
    let result = (|| {
        let restored = Zeroizing::new(transform(false, &handle)?);
        if restored.as_slice() != key {
            return Err(invalid(()));
        }
        config::atomic_write(path, &[PROTECTED, &handle].concat())
    })();
    #[cfg(target_os = "linux")]
    if result.is_err() {
        let _ = linux::forget(&handle);
    }
    result
}

const FORMAT: &str = "exoflow.credentials.v1";
const KEY_PREFIX: &[u8] = b"ExoFlow credential key v1\0";
const MAX_BYTES: usize = 1024 * 1024;
const INVALID: &str = "Cannot authenticate saved provider credentials. Restore the matching credential store and key.";
const UNSAFE: &str =
    "Provider storage requires private directories and owner-only files without links.";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    format: String,
    nonce: [u8; 12],
    ciphertext: String,
}

#[derive(Serialize, Deserialize)]
struct Secret(String);

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

type Accounts = BTreeMap<String, Secret>;

struct Store {
    root: PathBuf,
    private: PathBuf,
}

fn profile_store() -> Store {
    Store {
        root: config::provider_dir(),
        private: config::config_dir(),
    }
}

#[cfg(not(test))]
use profile_store as store;

pub(super) fn load(scope: &str) -> Result<Option<String>> {
    Ok(store().access(scope, Action::Load)?)
}

pub(super) fn save(scope: &str, secret: &str) -> Result<()> {
    store().access(scope, Action::Save(secret))?;
    Ok(())
}

pub(super) fn forget(scope: &str, rejected: &str) -> Result<()> {
    store().access(scope, Action::Forget(rejected))?;
    Ok(())
}

pub(super) fn clear() -> io::Result<()> {
    store().clear()
}

enum Action<'a> {
    Load,
    Save(&'a str),
    Forget(&'a str),
}

fn invalid(_: impl Sized) -> io::Error {
    io::Error::other(INVALID)
}

fn check_private(meta: &fs::Metadata, directory: bool) -> io::Result<()> {
    if !(if directory {
        meta.is_dir()
    } else {
        meta.is_file()
    }) {
        return Err(io::Error::other(UNSAFE));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.uid() != nix::unistd::Uid::effective().as_raw()
            || meta.mode() & 0o077 != 0
            || (!directory && meta.nlink() != 1)
        {
            return Err(io::Error::other(UNSAFE));
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other(UNSAFE));
        }
    }
    Ok(())
}

fn read_private(path: &Path, limit: usize) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        result => check_private(&result?, false)?,
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    check_private(&meta, false)?;
    if meta.len() > limit as u64 {
        return Err(invalid(()));
    }
    let mut bytes = Zeroizing::new(Vec::with_capacity(meta.len() as usize + 1));
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(invalid(()));
    }
    Ok(Some(bytes))
}

// Lock a stable object across the entire read-modify-rename operation. Never
// lock the replaced ciphertext inode. Bound contention on the terminal thread.
#[cfg(unix)]
fn lock_once(dir: &Path) -> io::Result<nix::fcntl::Flock<File>> {
    use nix::fcntl::{Flock, FlockArg};
    use std::os::unix::fs::OpenOptionsExt;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_DIRECTORY)
        .open(dir)?;
    check_private(&file.metadata()?, true)?;
    Flock::lock(file, FlockArg::LockExclusiveNonblock).map_err(|(_, e)| e.into())
}

#[cfg(windows)]
fn lock_once(dir: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(0x00200000) // FILE_FLAG_OPEN_REPARSE_POINT
        .open(dir.join(".exoflow-credentials.lock"))
        .map_err(|e| {
            if e.raw_os_error() == Some(32) {
                io::ErrorKind::WouldBlock.into()
            } else {
                e
            }
        })
}

#[cfg(unix)]
type Lock = nix::fcntl::Flock<File>;
#[cfg(windows)]
type Lock = File;

fn lock(dir: &Path) -> io::Result<Lock> {
    for _ in 0..50 {
        match lock_once(dir) {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            result => return result,
        }
    }
    Err(io::Error::other(
        "Provider credentials are busy. Retry in a moment.",
    ))
}

impl Store {
    fn vault_path(&self) -> PathBuf {
        self.root.join("credentials.json")
    }
    fn key_path(&self) -> PathBuf {
        self.private.join("credentials.key")
    }

    fn validate(&self) -> io::Result<()> {
        for dir in [&self.root, &self.private] {
            if !dir.is_absolute() || !config::valid_storage_path(dir) {
                return Err(io::Error::other(UNSAFE));
            }
        }
        Ok(())
    }

    fn key(&self, create: bool) -> io::Result<RandomizedNonceKey> {
        let path = self.key_path();
        let size = KEY_PREFIX.len() + AES_256_GCM.key_len();
        let data = match read_private(&path, MAX_KEY_FILE)? {
            Some(data) => {
                if let Some(payload) = data.strip_prefix(PROTECTED) {
                    let transform = platform(true)?.ok_or_else(|| invalid(()))?;
                    Zeroizing::new(transform(false, payload)?)
                } else {
                    if data.len() != size || !data.starts_with(KEY_PREFIX) {
                        return Err(invalid(()));
                    }
                    if let Some(transform) = platform(false)? {
                        store_key(&path, &data, transform)?;
                    }
                    data
                }
            }
            None if create => {
                let mut data = Zeroizing::new(vec![0; size]);
                data[..KEY_PREFIX.len()].copy_from_slice(KEY_PREFIX);
                aws_lc_rs::rand::fill(&mut data[KEY_PREFIX.len()..]).map_err(invalid)?;
                if let Some(transform) = platform(false)? {
                    store_key(&path, &data, transform)?;
                } else {
                    config::atomic_write(&path, &data)?;
                }
                data
            }
            None => return Err(invalid(())),
        };
        let key = data.strip_prefix(KEY_PREFIX).ok_or_else(|| invalid(()))?;
        RandomizedNonceKey::new(&AES_256_GCM, key).map_err(invalid)
    }

    fn envelope(&self) -> io::Result<Option<Envelope>> {
        let Some(bytes) = read_private(&self.vault_path(), MAX_BYTES)? else {
            return Ok(None);
        };
        let env: Envelope = serde_json::from_slice(&bytes).map_err(invalid)?;
        if env.format != FORMAT {
            return Err(invalid(()));
        }
        Ok(Some(env))
    }

    fn access(&self, scope: &str, action: Action<'_>) -> io::Result<Option<String>> {
        self.validate()?;
        if matches!(action, Action::Save(_)) {
            config::private_dir(&self.root)?;
            config::private_dir(&self.private)?;
        } else if !self.vault_path().try_exists()? {
            return Ok(None);
        }
        check_private(&self.private.symlink_metadata()?, true)?;
        check_private(&self.root.symlink_metadata()?, true)?;
        let _guard = lock(&self.private)?;
        let env = self.envelope()?;
        if env.is_none() && !matches!(action, Action::Save(_)) {
            return Ok(None);
        }
        // Never generate a replacement key if an existing vault cannot be opened.
        let key = self.key(env.is_none())?;
        let mut entries: Accounts = if let Some(env) = env {
            let mut data = Zeroizing::new(STANDARD.decode(env.ciphertext).map_err(invalid)?);
            let decrypted = key
                .open_in_place(Nonce::from(&env.nonce), Aad::from(FORMAT), &mut data)
                .map_err(invalid)?;
            serde_json::from_slice(decrypted).map_err(invalid)?
        } else {
            Accounts::new()
        };
        match action {
            Action::Load => return Ok(entries.get(scope).map(|s| s.0.clone())),
            Action::Save(secret) => {
                if scope.is_empty()
                    || scope.len() > 16384
                    || secret.is_empty()
                    || secret.len() > 8192
                {
                    return Err(io::Error::other("Invalid provider credential length"));
                }
                entries.insert(scope.into(), Secret(secret.into()));
            }
            Action::Forget(rejected) => {
                if entries.get(scope).is_none_or(|s| s.0 != rejected) {
                    return Ok(None);
                }
                entries.remove(scope);
            }
        }
        let mut data = Zeroizing::new(serde_json::to_vec(&entries).map_err(invalid)?);
        let nonce = key
            .seal_in_place_append_tag(Aad::from(FORMAT), &mut *data)
            .map_err(invalid)?;
        let encoded = serde_json::to_vec(&Envelope {
            format: FORMAT.into(),
            nonce: *nonce.as_ref(),
            ciphertext: STANDARD.encode(&*data),
        })
        .map_err(invalid)?;
        if encoded.len() > MAX_BYTES {
            return Err(io::Error::other("Provider credential store is full"));
        }
        config::atomic_write(&self.vault_path(), &encoded)?;
        Ok(None)
    }

    fn clear(&self) -> io::Result<()> {
        self.validate()?;
        if !self.vault_path().try_exists()? && !self.key_path().try_exists()? {
            return Ok(());
        }
        check_private(&self.private.symlink_metadata()?, true)?;
        let _guard = lock(&self.private)?;
        if self.root.try_exists()? {
            check_private(&self.root.symlink_metadata()?, true)?;
        }
        let env = self.envelope()?;
        let key = read_private(&self.key_path(), MAX_KEY_FILE)?;
        if let Some(bytes) = &key
            && !bytes.starts_with(KEY_PREFIX)
            && !bytes.starts_with(PROTECTED)
        {
            return Err(invalid(()));
        }
        #[cfg(target_os = "linux")]
        if let Some(handle) = key.as_ref().and_then(|v| v.strip_prefix(PROTECTED)) {
            linux::forget(handle)?;
        }
        if env.is_some() {
            fs::remove_file(self.vault_path())?;
        }
        if key.is_some() {
            fs::remove_file(self.key_path())?;
        }
        Ok(())
    }
}

// Even unfiltered unit tests of the SDK's provider APIs must not access the
// account's real credentials. Separate test threads never share a store.
#[cfg(all(test, target_os = "linux"))]
std::thread_local! {
    pub(super) static DISPOSABLE_PROFILE: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};
}
#[cfg(test)]
fn store() -> Store {
    #[cfg(target_os = "linux")]
    if DISPOSABLE_PROFILE.get() {
        return profile_store();
    }
    struct Sandbox(PathBuf);
    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    std::thread_local! {
        static ROOT: Sandbox = {
            let mut tag = [0u8; 12];
            aws_lc_rs::rand::fill(&mut tag).unwrap();
            let root=std::env::temp_dir().join(format!("exoflow-vault-{tag:x?}"));
            fs::create_dir(&root).unwrap();
            Sandbox(root)
        };
    }
    ROOT.with(|r| Store {
        root: r.0.join("providers"),
        private: r.0.join("config"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "chat\nhttps://example.invalid/team-1";
    const B: &str = "chat\nhttps://example.invalid/team-2";

    #[test]
    fn reopens_from_disk_rotates_and_only_forgets_a_matching_rejection() {
        assert!(load(A).unwrap().is_none());
        assert!(!store().root.exists());
        save(A, "Bearer first-fixture").unwrap();
        let saved = fs::read_to_string(store().vault_path()).unwrap();
        assert!(!saved.contains("first-fixture") && !saved.contains("example.invalid"));
        assert_eq!(load(A).unwrap().as_deref(), Some("Bearer first-fixture"));
        assert!(load(B).unwrap().is_none());
        save(A, "Bearer second-fixture").unwrap();
        save(B, "other-fixture").unwrap();
        forget(A, "Bearer first-fixture").unwrap();
        assert_eq!(load(A).unwrap().as_deref(), Some("Bearer second-fixture"));
        forget(A, "Bearer second-fixture").unwrap();
        assert!(load(A).unwrap().is_none());
        assert_eq!(load(B).unwrap().as_deref(), Some("other-fixture"));
        let vault = store();
        fs::write(vault.root.join("unrelated"), "keep").unwrap();
        clear().unwrap();
        assert!(!vault.key_path().exists() && !vault.vault_path().exists());
        assert!(vault.root.join("unrelated").exists());
        clear().unwrap();
        assert!(load(B).unwrap().is_none());
    }

    #[test]
    fn invalid_key_or_modified_envelope_cannot_overwrite_existing_data() {
        save(A, "Bearer test-fixture").unwrap();
        let vault = store();
        let original = fs::read(vault.vault_path()).unwrap();
        fs::remove_file(vault.key_path()).unwrap();
        assert!(save(A, "new").is_err());
        assert!(!vault.key_path().exists());
        assert_eq!(fs::read(vault.vault_path()).unwrap(), original);
        let _ = vault.key(true).unwrap();
        assert!(load(A).is_err());
        assert!(save(A, "new").is_err());
        clear().unwrap();
        save(A, "test-fixture").unwrap();
        let mut envelope = vault.envelope().unwrap().unwrap();
        envelope.nonce[0] ^= 1;
        let corrupt = serde_json::to_vec(&envelope).unwrap();
        fs::write(vault.vault_path(), &corrupt).unwrap();
        assert!(load(A).is_err());
        let err = save(A, "replacement-fixture").unwrap_err().to_string();
        assert!(!err.contains("fixture") && !err.contains("example.invalid"));
        assert_eq!(fs::read(vault.vault_path()).unwrap(), corrupt);
        clear().unwrap();
        config::atomic_write(&vault.vault_path(), br#"{"external":"keep"}"#).unwrap();
        assert!(clear().is_err());
        assert!(vault.vault_path().exists());
    }

    #[test]
    fn bounded_and_private() {
        let mut vault = store();
        vault.root = PathBuf::from("relative");
        assert!(vault.access(A, Action::Load).is_err());
        let mut vault = store();
        vault.private = PathBuf::new();
        assert!(vault.clear().is_err());
        let vault = store();
        save(A, "test-token").unwrap();
        assert!(save(B, &"x".repeat(8193)).is_err());
        assert_eq!(load(A).unwrap().as_deref(), Some("test-token"));
        fs::write(vault.vault_path(), vec![b'x'; MAX_BYTES + 1]).unwrap();
        assert!(load(A).is_err());
        assert!(save(B, "other").is_err());
        assert_eq!(
            vault.vault_path().metadata().unwrap().len(),
            MAX_BYTES as u64 + 1
        );
    }

    #[cfg(unix)]
    #[test]
    fn rejects_links_and_open_permissions() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
        save(A, "test-only").unwrap();
        let v = store();
        for dir in [&v.root, &v.private] {
            assert_eq!(dir.metadata().unwrap().mode() & 0o777, 0o700);
        }
        for path in [v.vault_path(), v.key_path()] {
            assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
            assert!(load(A).is_err());
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
            let link = path.with_extension("copy");
            fs::hard_link(&path, &link).unwrap();
            assert!(save(A, "other").is_err());
            fs::remove_file(&link).unwrap();
            fs::rename(&path, &link).unwrap();
            symlink(&link, &path).unwrap();
            assert!(clear().is_err());
            assert!(load(A).is_err());
            assert!(save(A, "other").is_err());
            fs::remove_file(&path).unwrap();
            fs::rename(&link, &path).unwrap();
        }
        fs::set_permissions(&v.root, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(save(A, "other").is_err());
        assert!(load(A).is_err());
    }

    #[test]
    fn concurrent_writers_preserve_other_accounts() {
        let mut writers = Vec::new();
        for id in 0..6 {
            let vault = store();
            writers.push(std::thread::spawn(move || {
                vault
                    .access(&id.to_string(), Action::Save("test-secret"))
                    .unwrap();
            }));
        }
        for writer in writers {
            writer.join().unwrap();
        }
        for id in 0..6 {
            assert_eq!(
                load(&id.to_string()).unwrap().as_deref(),
                Some("test-secret")
            );
        }
    }
}
