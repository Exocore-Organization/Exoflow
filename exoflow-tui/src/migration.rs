//! The Flutter client owned display preferences, not a local chat database.
//! Preserve the Android KeyStore connection and all host-owned data in place.
use crate::settings;
use exoflow_sdk::config::{atomic_write, config_dir};
use serde_json::{Value, json};
use std::{fs, io, path::Path};

pub(crate) fn preferences(raw: &str) -> io::Result<Value> {
    if raw.len() > 16 * 1024 {
        return Err(io::Error::other("Mobile preferences too large"));
    }
    let v: Value = serde_json::from_str(raw)?;
    let mut out = json!({});
    for (key, lo, hi) in [
        ("accentIndex", 0, 11),
        ("syntaxTheme", 0, 4),
        ("shellStyle", 1, 5),
        ("chatTextSize", 0, 3),
    ] {
        if let Some(n) = v[key].as_u64() {
            out[key] = json!(n.clamp(lo, hi))
        }
    }
    for key in ["petEnabled", "collapseStepsWhenDone"] {
        if v[key].is_boolean() {
            out[key] = v[key].clone()
        }
    }
    if matches!(v["themeChoice"].as_str(), Some("auto" | "light" | "dark")) {
        out["themeChoice"] = v["themeChoice"].clone()
    }
    if out == json!({}) {
        return Err(io::Error::other("No recognized Flutter preferences"));
    }
    Ok(out)
}
pub fn import(raw: &str) -> io::Result<String> {
    let mut settings = settings::load();
    if settings["mobileMigrationVersion"].as_u64().unwrap_or(0) >= 1 {
        return Ok("Mobile preferences already imported".into());
    }
    let incoming = preferences(raw)?;
    let backup = config_dir().join("migrations/mobile-ui-v1.json");
    let before = settings["mobileUi"].clone();
    let mut merged = incoming;
    if let Some(obj) = before.as_object() {
        for (k, v) in obj {
            merged[k] = v.clone()
        }
    }
    if !backup.exists() {
        atomic_write(
            &backup,
            &serde_json::to_vec(&json!({"schema":1,"before":before,"after":merged}))?,
        )?
    }
    settings["mobileUi"] = merged;
    settings["mobileMigrationVersion"] = json!(1);
    settings::save(&settings)?;
    Ok("Imported mobile UI preferences".into())
}
pub fn file(path: &Path) -> io::Result<String> {
    let m = fs::symlink_metadata(path)?;
    if !m.is_file() || m.len() > 16384 {
        return Err(io::Error::other("Expected a small JSON preference export"));
    }
    import(&fs::read_to_string(path)?)
}
pub fn rollback() -> io::Result<String> {
    let mut cfg = settings::load();
    let backup = config_dir().join("migrations/mobile-ui-v1.json");
    let data: Value = serde_json::from_slice(&fs::read(&backup)?)?;
    if data["schema"] != 1 || cfg["mobileMigrationVersion"] != 1 || cfg["mobileUi"] != data["after"]
    {
        return Err(io::Error::other(
            "Preferences changed or migration inactive. No data replaced.",
        ));
    }
    cfg["mobileUi"] = data["before"].clone();
    cfg["mobileMigrationVersion"] = json!(0);
    settings::save(&cfg)?;
    Ok("Restored earlier UI preferences".into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_whitelists_only_visual_preferences() {
        let v=preferences(r#"{"accentIndex":100,"themeChoice":"dark","token":"unused","accessMode":"full","petEnabled":false}"#).unwrap();
        assert_eq!(
            v,
            json!({"accentIndex":11,"themeChoice":"dark","petEnabled":false})
        );
        assert!(preferences("{}").is_err());
    }
}
