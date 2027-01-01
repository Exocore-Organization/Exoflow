//! Settings defaults, migration, persistence, and safe display helpers.

use std::{fs, io::Read};

use exoflow_sdk::config::config_dir;
use serde_json::{Map, Value, json};

const MAX_SETTINGS_BYTES: usize = 1024 * 1024;
pub const DEFAULT_SUBAGENT_COUNT: usize = 5;
pub const MAX_SUBAGENT_COUNT: usize = 10;

pub fn default_model() -> &'static str {
    "chatgpt-free"
}

pub fn restored_model(model: String) -> String {
    if supported_source(&model) {
        model
    } else {
        default_model().into()
    }
}

pub fn defaults() -> Value {
    json!({
        "retentionDays":0,"accessMode": "ask", "model": default_model(), "modelSource": "exocore", "theme": "off",
        "mascot":"hd", "animationSpeed":100,"reducedMotion":false,"customThemes":{}, "syntaxTheme": "exocore", "highlightColor": "orange", "fontSize": 14,
        "showTokens": false, "contextLimit": "auto", "autoWebSearch": false,
        "webServerPort": 3000,
        "subagentCount": DEFAULT_SUBAGENT_COUNT, "subagentEnabled": true,
        "exocoreApiKey": null
    })
}

pub fn normalize_count(value: Option<&Value>, fallback: usize) -> usize {
    let fallback = fallback.min(MAX_SUBAGENT_COUNT);
    let Some(value) = value else { return fallback };
    let number = value
        .as_u64()
        .or_else(|| value.as_str()?.parse::<u64>().ok());
    number
        .map(|n| (n as usize).min(MAX_SUBAGENT_COUNT))
        .unwrap_or(fallback)
}

pub fn load() -> Value {
    let mut settings = defaults();
    let path = config_dir().join("settings.json");
    if fs::symlink_metadata(&path)
        .ok()
        .is_some_and(|metadata| metadata.file_type().is_symlink())
    {
        return settings;
    }
    let Ok(file) = fs::File::open(path) else {
        return settings;
    };
    if file
        .metadata()
        .ok()
        .is_none_or(|metadata| metadata.len() > MAX_SETTINGS_BYTES as u64)
    {
        return settings;
    }
    let mut bytes = Vec::new();
    if file
        .take(MAX_SETTINGS_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() > MAX_SETTINGS_BYTES
    {
        return settings;
    }
    let Ok(saved) = serde_json::from_slice::<Value>(&bytes) else {
        return settings;
    };
    let Some(saved_object) = saved.as_object() else {
        return settings;
    };
    let Some(object) = settings.as_object_mut() else {
        return settings;
    };
    for (key, value) in saved_object {
        object.insert(key.clone(), value.clone());
    }
    migrate(&mut settings, saved_object);
    settings
}

pub fn supported_source(id: &str) -> bool {
    matches!(id, "chatgpt-free" | "deepseek-free")
        || id.starts_with("custom/")
        || id.starts_with("ollama/")
        || id.starts_with("ollama:")
}

fn migrate(settings: &mut Value, original: &Map<String, Value>) {
    let Some(object) = settings.as_object_mut() else {
        return;
    };
    let count = normalize_count(object.get("subagentCount"), DEFAULT_SUBAGENT_COUNT);
    object.insert("subagentCount".into(), json!(count));
    // An old always-allow preference now grants bounded workspace edits only.
    let mode = match original.get("accessMode").and_then(Value::as_str) {
        Some(valid @ ("ask" | "read-only" | "workspace")) => valid,
        None if !original.contains_key("accessMode")
            && original.get("alwaysAllowAccess") == Some(&Value::Bool(true)) =>
        {
            "workspace"
        }
        _ => "ask",
    };
    object.insert("accessMode".into(), json!(mode));
    for stale_key in [
        "alwaysAllowAccess",
        "openRouterApiKey",
        "openRouterModels",
        "deepSeekApiKey",
        "deepSeekSaveLogin",
        "deepSeekProxyModels",
        "nvidiaModels",
        "freellmapiApiKey",
        "freellmapiBaseUrl",
        "freellmapiModels",
    ] {
        object.remove(stale_key);
    }
    object.insert("modelSource".into(), json!("exocore"));
    let old_themes = [
        "github",
        "github-dark",
        "one-dark",
        "dracula",
        "ansi-dark",
        "atom-one-dark",
        "ayu-dark",
        "default-dark",
        "dracula-dark",
        "holiday-dark",
        "shades-of-purple-dark",
        "solarized-dark",
        "tokyo-night-dark",
        "night-owl-dark",
        "monokai-dark",
        "nord-dark",
        "catppuccin-mocha",
        "gruvbox-dark",
        "material-dark",
        "rose-pine-dark",
        "kanagawa-dark",
        "ansi-light",
        "ayu-light",
        "solarized-light",
        "quiet-light",
    ];
    let theme = object.get("theme").and_then(Value::as_str).unwrap_or("");
    if old_themes.contains(&theme) && !original.contains_key("syntaxTheme") {
        object.insert("syntaxTheme".into(), Value::String(theme.to_owned()));
        object.insert("theme".into(), json!("off"));
    }
    let invalid_model = object
        .get("model")
        .and_then(Value::as_str)
        .is_none_or(|model| !supported_source(model));
    if invalid_model {
        object.insert("model".into(), json!(default_model()));
    }
}

pub fn save(settings: &Value) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(settings).map_err(std::io::Error::other)?;
    if bytes.len() > MAX_SETTINGS_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "settings exceed 1 MiB",
        ));
    }
    exoflow_sdk::config::atomic_write(&config_dir().join("settings.json"), &bytes)
}

pub fn display_value(key: &str, value: &Value) -> String {
    if key.to_ascii_lowercase().contains("apikey") || key.to_ascii_lowercase().contains("api_key") {
        let text = value.as_str().unwrap_or("");
        let chars = text.chars().collect::<Vec<_>>();
        if chars.is_empty() {
            return "(empty)".into();
        }
        return "••••••••".into();
    }
    match value {
        Value::Bool(value) => {
            if *value {
                "ON".into()
            } else {
                "OFF".into()
            }
        }
        Value::Null => "(unset)".into(),
        _ => value
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| value.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_subagent_count_and_uses_default_for_invalid_values() {
        assert_eq!(normalize_count(Some(&json!(80)), 5), 10);
        assert_eq!(normalize_count(Some(&json!(0)), 5), 0);
        assert_eq!(normalize_count(Some(&json!("bad")), 5), 5);
    }

    #[test]
    fn migration_replaces_old_auto_approval_without_overriding_explicit_modes() {
        for (mut saved, expected) in [
            (json!({"alwaysAllowAccess": true}), "workspace"),
            (
                json!({"alwaysAllowAccess": true,"accessMode":"read-only"}),
                "read-only",
            ),
            (
                json!({"alwaysAllowAccess": true,"accessMode":"full"}),
                "ask",
            ),
            (json!({"alwaysAllowAccess": false}), "ask"),
        ] {
            let original = saved.as_object().unwrap().clone();
            migrate(&mut saved, &original);
            assert_eq!(saved["accessMode"], expected);
            assert!(saved.get("alwaysAllowAccess").is_none());
        }
    }
    #[test]
    fn masks_credentials_at_every_length() {
        assert_eq!(display_value("exocoreApiKey", &json!("")), "(empty)");
        assert_eq!(display_value("exocoreApiKey", &json!("secret")), "••••••••");
        assert_eq!(
            display_value("api_key", &json!("1234567890123456")),
            "••••••••"
        );
        assert_eq!(
            display_value("model", &json!("chatgpt-free")),
            "chatgpt-free"
        );
    }

    #[test]
    fn defaults_include_permission_and_context_safety() {
        let value = defaults();
        assert_eq!(value["accessMode"], "ask");
        assert_eq!(value["contextLimit"], "auto");
        assert_eq!(value["subagentCount"], 5);
        assert_eq!(value["model"], default_model());
        assert_eq!(value["modelSource"], "exocore");
    }

    #[test]
    fn migrate_coerces_removed_provider_models_to_current_default() {
        for stale in [
            "freellmapi/retired",
            "deepseek-legacy",
            "openrouter/gpt-4o",
            "nvidia/llama-3",
            "",
        ] {
            let mut settings = json!({
                "freellmapiApiKey": "test-only",
                "model": stale,
                "modelSource": "nvidia",
                "deepSeekApiKey": "sk-old",
                "openRouterApiKey": "or-old",
            });
            let orig = settings.as_object().unwrap().clone();
            migrate(&mut settings, &orig);
            assert_eq!(settings["model"], default_model());
            assert_eq!(settings["modelSource"], "exocore");
            assert!(settings.get("deepSeekApiKey").is_none());
            assert!(settings.get("openRouterApiKey").is_none());
            assert!(settings.get("freellmapiApiKey").is_none());
        }
    }
}
