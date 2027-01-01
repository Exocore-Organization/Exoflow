mod storage;
use std::{
    collections::HashSet,
    env, fs,
    io::{self, IsTerminal, Read, Write},
    path::{Path, PathBuf},
};
pub use storage::{
    ANDROID_SHARED, data_dir, migrate_legacy_config_dir, previous_dirs, private_dir, project_dir,
    project_skills, valid_storage_path,
};

use serde_json::Value;

use crate::{
    api::ApiConfig,
    error::Result,
    terminal_fox::render_fox_sprite_lines,
    terminal_theme::{BrandColors, resolve_terminal_brand_colors},
};

const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

fn read_config(path: &std::path::Path) -> Option<String> {
    if !valid_storage_path(path.parent()?) || !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    let mut limited = file.take(MAX_CONFIG_BYTES + 1);
    let mut contents = String::new();
    limited.read_to_string(&mut contents).ok()?;
    (contents.len() as u64 <= MAX_CONFIG_BYTES).then_some(contents)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelSource {
    Exocore,
}

pub fn allowed_exocore_models(models: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    models
        .into_iter()
        .map(|id| id.trim().to_owned())
        .filter(|id| {
            matches!(id.as_str(), "chatgpt-free" | "deepseek-free") && seen.insert(id.clone())
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelCatalog {
    pub models: Vec<String>,
    /// Source modules missing from the audited TypeScript tree.
    pub unresolved_sources: Vec<&'static str>,
}

fn home_dir() -> PathBuf {
    #[cfg(windows)]
    let home = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME"));
    #[cfg(not(windows))]
    let home = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE"));
    home.map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn custom_root() -> Option<PathBuf> {
    ["EXOFLOW_HOME", "EXOFLOW_DATA_DIR", "EXOCODE_HOME"]
        .into_iter()
        .filter_map(env::var_os)
        .find(|s| !s.is_empty())
        .map(PathBuf::from)
}

// The target need not exist yet. Canonicalizing it and trusting the original
// string on error would allow ".." and symlinks above a missing subfolder.
#[cfg(any(target_os = "android", test))]
fn private_override(root: &Path, home: &Path) -> bool {
    root.is_absolute() && root.starts_with(home) && valid_storage_path(root)
}

pub fn config_dir() -> PathBuf {
    if let Some(root) = custom_root() {
        #[cfg(target_os = "android")]
        if !private_override(&root, &home_dir()) {
            return default_config_dir();
        }
        return root;
    }
    default_config_dir()
}

/// Private provider credentials and server addresses. A missing home must
/// never make the launch workspace the implicit credential store. An empty
/// result signals that a private absolute root could not be resolved.
pub fn provider_dir() -> PathBuf {
    #[cfg(target_os = "linux")]
    if custom_root().is_none() {
        return default_provider_dir();
    }
    let dir = config_dir();
    if dir.is_absolute() {
        dir
    } else {
        PathBuf::new()
    }
}

#[cfg(target_os = "linux")]
fn default_provider_dir() -> PathBuf {
    env::home_dir()
        .filter(|home| home.is_absolute())
        .map(|home| home.join("exocore/exFlow"))
        .unwrap_or_default()
}

/// Active and default profile folders stay private even when a user runs
/// ExoFlow from their home directory with an explicit storage override.
pub(crate) fn private_roots() -> Vec<PathBuf> {
    let mut roots = Vec::with_capacity(4);
    let mut protect = |dir: PathBuf| {
        if !dir.is_absolute() {
            return;
        }
        // On Windows, workspace_path uses canonicalized verbatim paths.
        #[cfg(windows)]
        let dir = dir.canonicalize().unwrap_or(dir);
        if !roots.contains(&dir) {
            roots.push(dir);
        }
    };
    for dir in [config_dir(), data_dir(), provider_dir()] {
        if !dir.as_os_str().is_empty()
            && let Ok(dir) = std::path::absolute(dir)
        {
            protect(dir);
        }
    }
    if custom_root().is_some() {
        protect(default_config_dir());
        #[cfg(target_os = "linux")]
        protect(default_provider_dir());
    }
    roots
}

fn default_config_dir() -> PathBuf {
    let home = home_dir();
    #[cfg(windows)]
    return env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join("AppData/Local"))
        .join("Exocore/ExoFlow");
    #[cfg(target_os = "android")]
    return home.join(".local/share/exocore/exoflow");
    #[cfg(not(any(windows, target_os = "android")))]
    home.join("exocore/exoflow")
}

/// Only change file permissions on newly created files. An override may refer to an existing directory.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("missing parent"))?;
    private_dir(dir)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let tmp = dir.join(format!(".exoflow-{}-{stamp}.tmp", std::process::id()));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&tmp)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub fn legacy_config_dir() -> Option<PathBuf> {
    (custom_root().is_none() && !config_dir().join(".reset-v1").exists())
        .then(|| home_dir().join(".exocode"))
}

fn extension_dir() -> PathBuf {
    env::var_os("EXOFLOW_PROVIDER_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| config_dir().join("models/free"))
}
pub(crate) fn routing_instructions(model: &str) -> String {
    let Some(folder) = model
        .strip_suffix("-free")
        .filter(|v| matches!(*v, "chatgpt" | "deepseek"))
    else {
        return String::new();
    };
    read_config(&extension_dir().join(folder).join("instructions.txt"))
        .filter(|s| s.len() < 16384)
        .unwrap_or_default()
}
// Conflicting declarations are resolved towards the smaller positive limit.
pub(crate) fn advertised_window(model: &Value) -> Option<usize> {
    [
        "context_window",
        "contextWindow",
        "max_context_window",
        "context_length",
    ]
    .iter()
    .filter_map(|key| model[*key].as_u64())
    .filter_map(|n| usize::try_from(n).ok())
    .filter(|n| *n > 0)
    .min()
}

/// Private Exocore endpoints can declare individual context limits. A
/// missing declaration must not infer capacity from the other endpoint.
pub fn exocore_window(model: &str) -> Option<usize> {
    window_from(&extension_dir(), model)
}

fn window_from(root: &Path, model: &str) -> Option<usize> {
    let folder = model
        .strip_suffix("-free")
        .filter(|v| matches!(*v, "chatgpt" | "deepseek"))?;
    let contents = read_config(&root.join(folder).join("provider.json"))?;
    let row: Value = serde_json::from_str(&contents).ok()?;
    if !row["baseUrl"].as_str()?.starts_with("https://") {
        return None;
    }
    advertised_window(&row["chatEndpoints"][model])
}

fn catalog_from(root: &Path) -> ApiConfig {
    let mut merged = ApiConfig::default();
    let mut entries = std::collections::HashMap::new();
    for name in ["chatgpt", "deepseek"] {
        let Some(contents) = read_config(&root.join(name).join("provider.json")) else {
            continue;
        };
        let Ok(config) = serde_json::from_str::<ApiConfig>(&contents) else {
            continue;
        };
        let Some(url) = config.base_url.filter(|url| url.starts_with("https://")) else {
            continue;
        };
        if merged.base_url.as_ref().is_some_and(|base| base != &url) {
            continue;
        }
        let id = format!("{name}-free");
        if let Some(endpoint) = config.chat_endpoints.and_then(|mut v| v.remove(&id)) {
            merged.base_url = Some(url);
            merged.provider = config.provider;
            entries.insert(id, endpoint);
        }
    }
    merged.available_models = Some(
        ["chatgpt-free", "deepseek-free"]
            .into_iter()
            .filter(|s| entries.contains_key(*s))
            .map(str::to_owned)
            .collect(),
    );
    merged.chat_endpoints = Some(entries);
    merged
}
pub fn load_apis() -> ApiConfig {
    catalog_from(&extension_dir())
}
pub fn get_base_url() -> String {
    load_apis().base_url.unwrap_or_default()
}

fn model_values(config: &ApiConfig) -> Vec<String> {
    if let Some(models) = &config.available_models {
        return models
            .iter()
            .filter(|model| !model.is_empty())
            .cloned()
            .collect();
    }
    let Some(apis) = &config.apis else {
        return Vec::new();
    };
    let mut models = Vec::new();
    if let Some(map) = apis.as_object() {
        for value in map.values() {
            if let Some(values) = value.as_array() {
                models.extend(values.iter().filter_map(Value::as_str).map(str::to_owned));
            }
        }
    }
    models
}

pub fn get_model_catalog() -> ModelCatalog {
    let mut models = get_exocore_models();
    models.extend(crate::providers::installed().iter().map(|p| p.id()));
    ModelCatalog {
        models,
        unresolved_sources: Vec::new(),
    }
}

pub fn get_exocore_models() -> Vec<String> {
    allowed_exocore_models(model_values(&load_apis()))
}

/// Return installed Exocore models and registered provider connections.
pub fn get_models() -> Vec<String> {
    get_model_catalog().models
}

pub fn valid_username(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= 64 && !name.chars().any(char::is_control)
}
pub fn load_username() -> String {
    let path = config_dir().join("username.json");
    read_config(&path)
        .and_then(|contents| serde_json::from_str::<Value>(&contents).ok())
        .and_then(|value| {
            value
                .get("username")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .filter(|s| valid_username(s))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

pub fn save_username(name: &str) -> Result<()> {
    if !valid_username(name) {
        return Err(crate::error::SdkError::new(
            "Use a name of 1–64 printable characters.",
        ));
    }
    let dir = config_dir();
    let bytes = serde_json::to_vec_pretty(&serde_json::json!({"username": name}))?;
    atomic_write(&dir.join("username.json"), &bytes)?;
    Ok(())
}

fn load_welcome_colors() -> BrandColors {
    let theme = read_config(&config_dir().join("settings.json"))
        .and_then(|contents| serde_json::from_str::<Value>(&contents).ok())
        .and_then(|settings| {
            settings
                .get("syntaxTheme")
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
    resolve_terminal_brand_colors(theme.as_deref())
}

fn color(hex: &str) -> String {
    if !io::stdout().is_terminal() || env::var_os("NO_COLOR").is_some() {
        return String::new();
    }
    let Some(value) = hex.strip_prefix('#') else {
        return String::new();
    };
    if value.len() != 6 {
        return String::new();
    }
    match (
        u8::from_str_radix(&value[0..2], 16),
        u8::from_str_radix(&value[2..4], 16),
        u8::from_str_radix(&value[4..6], 16),
    ) {
        (Ok(r), Ok(g), Ok(b)) => format!("\x1b[38;2;{r};{g};{b}m"),
        _ => String::new(),
    }
}

fn welcome_panel(colors: BrandColors) -> String {
    let border = color(colors.border);
    let accent = color(colors.accent);
    let mut lines = vec![format!(
        "{border}╭{accent} ExoFlow ═══════════════════════════════════════════{border}╮"
    )];
    for line in render_fox_sprite_lines(colors.accent, 28) {
        lines.push(format!("{border}│{:^48}│", line));
    }
    lines.extend([
        format!("{border}│{:^48}│", "Welcome to ExoFlow!"),
        format!("{border}│{:^48}│", "Your AI coding assistant"),
        format!("{border}╰{}╯", "─".repeat(48)),
    ]);
    lines.join("\n")
}

pub async fn onboard_username() -> Result<String> {
    let existing = load_username();
    if !existing.is_empty() {
        return Ok(existing);
    }
    let colors = load_welcome_colors();
    tokio::task::spawn_blocking(move || {
        println!("{}", welcome_panel(colors));
        print!("  Enter your name › ");
        io::stdout().flush()?;
        let mut name = String::new();
        io::stdin().read_line(&mut name)?;
        let name = name.trim();
        let final_name = if name.is_empty() { "User" } else { name };
        save_username(final_name)?;
        println!("\n  Welcome, {final_name}! Let's code.\n");
        Ok(final_name.to_owned())
    })
    .await
    .map_err(|error| crate::error::SdkError::new(error.to_string()))?
}

// Compatibility spellings for callers migrating directly from the TypeScript SDK.
#[allow(non_snake_case)]
pub fn loadApis() -> ApiConfig {
    load_apis()
}
#[allow(non_snake_case)]
pub fn getModels() -> Vec<String> {
    get_models()
}
#[allow(non_snake_case)]
pub fn getBaseUrl() -> String {
    get_base_url()
}
#[allow(non_snake_case)]
pub fn loadUsername() -> String {
    load_username()
}
#[allow(non_snake_case)]
pub fn saveUsername(name: &str) -> Result<()> {
    save_username(name)
}
#[allow(non_snake_case)]
pub async fn onboardUsername() -> Result<String> {
    onboard_username().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_windows_are_scoped_to_the_exact_endpoint() {
        let root = std::env::temp_dir().join(format!("exo-windows-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let dir = root.join("chatgpt");
        fs::create_dir(&dir).unwrap();
        fs::write(
            dir.join("provider.json"),
            r#"{
            "baseUrl":"https://example.invalid",
            "chatEndpoints":{
                "chatgpt-free":{"path":"/chat","messageField":"message","contextWindow":65536},
                "deepseek-free":{"path":"/chat","messageField":"message","contextWindow":262144}
            }
        }"#,
        )
        .unwrap();
        assert_eq!(window_from(&root, "chatgpt-free"), Some(65536));
        assert_eq!(window_from(&root, "deepseek-free"), None);
        assert_eq!(window_from(&root, "../chatgpt-free"), None);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn android_overrides_require_a_private_descendant() {
        let d = std::env::temp_dir().join(format!("exo-android-root-{}", std::process::id()));
        let home = d.join("home");
        fs::create_dir_all(&home).unwrap();
        assert!(private_override(&home.join("new/profile"), &home));
        assert!(!private_override(&d.join("outside"), &home));
        assert!(!private_override(&home.join("../outside/new"), &home));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&d, home.join("shared")).unwrap();
            let path = home.join("shared/missing/nested/profile");
            assert!(!private_override(&path, &home));
            assert!(atomic_write(&path.join("settings.json"), b"{}").is_err());
            assert!(!d.join("missing").exists());
        }
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn allowed_exocore_models_filters_removed_and_deduplicates() {
        let filtered = allowed_exocore_models(vec![
            "nvidia/llama".into(),
            "chatgpt-free".into(),
            "deepseek-free".into(),
            "chatgpt-free".into(),
        ]);
        assert_eq!(filtered, vec!["chatgpt-free", "deepseek-free"]);
        assert!(
            catalog_from(&std::env::temp_dir().join("absent-catalog"))
                .base_url
                .is_none()
        );
        assert!(allowed_exocore_models(vec![]).is_empty());
    }
}
