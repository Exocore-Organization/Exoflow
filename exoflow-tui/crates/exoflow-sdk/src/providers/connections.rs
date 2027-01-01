//! Provider metadata is independent of the workspace and conversation root.
use super::{Provider, Result, SdkError, exollmai, validated_endpoint};
use crate::config::{self, atomic_write};
use std::{fs, io::Read, path::PathBuf};

pub(super) fn path(file: &str) -> Result<PathBuf> {
    let dir = config::provider_dir();
    if !dir.is_absolute() || !config::valid_storage_path(&dir) {
        return Err(SdkError::new(
            "Unsafe provider storage directory. Check --storage.",
        ));
    }
    Ok(dir.join(file))
}

// Read the old catalog until the next successful write. This keeps existing
// sessions usable without importing a second, possibly conflicting catalog.
pub(super) fn profiles() -> Result<PathBuf> {
    let current = path("providers.json")?;
    let old = config::config_dir().join("providers.json");
    if old != current
        && old.is_absolute()
        && config::valid_storage_path(&config::config_dir())
        && !current.try_exists()?
        && current.symlink_metadata().is_err()
        && old.try_exists()?
    {
        return Ok(old);
    }
    Ok(current)
}

const URL_FILE: &str = "exollmai-servers.json";
const MAX_BYTES: u64 = 128 * 1024;
fn urls() -> Result<Vec<String>> {
    let file = path(URL_FILE)?;
    let meta = match file.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        other => other?,
    };
    let bad = || SdkError::new("Invalid ExoLlmAI server list. Check --storage.");
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(bad());
    }
    let mut bytes = Vec::new();
    fs::File::open(file)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES as usize {
        return Err(bad());
    }
    let list: Vec<String> = serde_json::from_slice(&bytes).map_err(|_| bad())?;
    for base in &list {
        if base.len() > 2048
            || base.chars().any(char::is_whitespace)
            || validated_endpoint(base).is_err()
        {
            return Err(bad());
        }
    }
    Ok(list)
}

pub(super) fn save_server(models: &[Provider]) -> Result<()> {
    let Some(base) = models.first().and_then(exollmai::base_url) else {
        return Err(SdkError::new("No ExoLlmAI server to save"));
    };
    validated_endpoint(base)?;
    if base.len() > 2048 {
        return Err(SdkError::new("Server URL exceeds 2048 bytes"));
    }
    let mut list = urls()?;
    if list.first().is_some_and(|v| v == base) {
        return Ok(());
    }
    list.retain(|v| v != base);
    list.insert(0, base.to_string());
    list.truncate(32);
    atomic_write(&path(URL_FILE)?, &serde_json::to_vec_pretty(&list)?)?;
    Ok(())
}

pub(super) fn saved_urls() -> Result<Vec<String>> {
    let mut list = urls()?;
    // Include previously registered servers that predate the separate URL list.
    for p in super::installed() {
        if let Some(base) = exollmai::base_url(&p)
            && !base.chars().any(char::is_whitespace)
            && !list.iter().any(|v| v == base)
        {
            list.push(base.to_owned());
        }
    }
    list.retain(|base| base != exollmai::LOCAL);
    Ok(list)
}

pub(super) fn clear() -> std::io::Result<()> {
    let dir = config::provider_dir();
    if !dir.is_absolute() || !config::valid_storage_path(&dir) {
        return Err(std::io::Error::other("Invalid provider directory"));
    }
    super::vault::clear()?;
    for name in ["providers.json", URL_FILE] {
        let file = dir.join(name);
        match file.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
            Ok(meta) if meta.is_file() || meta.is_symlink() => fs::remove_file(file)?,
            Ok(_) => return Err(std::io::Error::other("Unexpected provider storage path")),
        }
    }
    Ok(())
}
