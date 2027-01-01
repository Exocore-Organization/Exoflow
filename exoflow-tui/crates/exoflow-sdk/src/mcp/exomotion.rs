//! Server identity and bounded visual artifacts for the local ExoMotion editor.
use crate::{Result, SdkError};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::Value;
use std::path::PathBuf;

pub const URL: &str = "http://127.0.0.1:20343/mcp";
pub fn verify(info: &Value, tools: &[Value]) -> Result<()> {
    if info["name"] != "exomotion-local"
        || !["project_get", "layer_add", "skill_read"]
            .iter()
            .all(|name| tools.iter().any(|v| v["name"] == *name))
    {
        return Err(SdkError::new(
            "Unexpected service on the ExoMotion endpoint",
        ));
    }
    Ok(())
}
pub fn save_preview(result: &Value) -> Result<PathBuf> {
    let encoded = result["content"]
        .as_array()
        .and_then(|v| {
            v.iter()
                .find(|part| part["type"] == "image" && part["mimeType"] == "image/png")
        })
        .and_then(|v| v["data"].as_str())
        .filter(|s| s.len() <= super::MAX_MCP_RESULT_BYTES)
        .ok_or_else(|| SdkError::new("No bounded PNG in editor reply"))?;
    let bytes = STANDARD
        .decode(encoded)
        .map_err(|_| SdkError::new("Invalid preview encoding"))?;
    if bytes.len() < 33 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        return Err(SdkError::new("Invalid editor preview"));
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let path = crate::config::config_dir()
        .join("artifacts")
        .join(format!("preview-{}-{stamp}.png", std::process::id()));
    crate::config::atomic_write(&path, &bytes)?;
    Ok(path)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn wrong_identity_or_content() {
        let tools = ["project_get", "layer_add", "skill_read"].map(|name| json!({"name":name}));
        assert!(verify(&json!({"name":"other"}), &tools).is_err());
        assert!(verify(&json!({"name":"exomotion-local"}), &tools).is_ok());
        assert!(
            save_preview(
                &json!({"content":[{"type":"image","mimeType":"image/png","data":"YQ=="}]})
            )
            .is_err()
        );
    }
}
