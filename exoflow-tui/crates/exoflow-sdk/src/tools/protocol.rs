//! Stable, serializable results for clients. Text-only SDK calls remain supported.
use super::{ToolContext, ToolDefinition, get_tool, normalize_tool_call};
use crate::error::{Result, SdkError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Completed,
    Failed,
    Cancelled,
    TimedOut,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolReport {
    pub status: Status,
    pub output: String,
    pub duration_ms: u64,
    pub exit_code: Option<i32>,
    pub truncated: bool,
    pub artifact: Option<PathBuf>,
}
impl ToolReport {
    pub fn completed(output: String) -> Self {
        Self {
            status: Status::Completed,
            output,
            duration_ms: 0,
            exit_code: None,
            truncated: false,
            artifact: None,
        }
    }
    pub fn failed(&self) -> bool {
        self.status != Status::Completed
    }
    pub fn summary(&self) -> String {
        let code = self
            .exit_code
            .map(|c| format!(" · exit {c}"))
            .unwrap_or_default();
        let extra = if self.truncated { " · truncated" } else { "" };
        format!("{:?}{code} · {} ms{extra}", self.status, self.duration_ms)
    }
    pub fn limit(&mut self, cap: usize) {
        if self.output.len() <= cap {
            return;
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = crate::config::config_dir()
            .join("artifacts")
            .join(format!("tool-{}-{stamp}.txt", std::process::id()));
        if self.artifact.is_none()
            && crate::config::atomic_write(&path, self.output.as_bytes()).is_ok()
        {
            self.artifact = Some(path)
        }
        let mut n = cap;
        while !self.output.is_char_boundary(n) {
            n -= 1;
        }
        self.output.truncate(n);
        self.truncated = true;
    }
}
pub fn validate(def: &ToolDefinition, input: &Value) -> Result<()> {
    if super::local_name(&def.name) == "cshell" {
        return super::JobAction::parse(input).map(|_| ());
    }
    let fields = input
        .as_object()
        .ok_or_else(|| SdkError::new("Tool arguments must be a JSON object"))?;
    let schema = &def.input_schema;
    if let Some(required) = schema["required"].as_array() {
        for key in required.iter().filter_map(Value::as_str) {
            if !fields.contains_key(key) {
                return Err(SdkError::new(format!("Missing required argument {key}")));
            }
        }
    }
    for (name, value) in fields {
        let item = &schema["properties"][name];
        let ok = match item["type"].as_str() {
            Some("string") => value.as_str().is_some_and(|s| {
                s.len() <= 2 * 1024 * 1024
                    && !s.contains('\0')
                    && (matches!(name.as_str(), "content" | "newText" | "oldText")
                        || !s.trim().is_empty())
            }),
            Some("integer") => value.is_i64() || value.is_u64(),
            Some("number") => value.is_number(),
            Some("boolean") => value.is_boolean(),
            Some("array") => value.as_array().is_some_and(|a| {
                a.len() <= 1024
                    && (item["items"]["type"] != "string" || a.iter().all(Value::is_string))
            }),
            Some("object") => value.is_object(),
            _ => schema["additionalProperties"] != false,
        };
        if !ok
            || item["enum"]
                .as_array()
                .is_some_and(|values| !values.contains(value))
        {
            return Err(SdkError::new(format!(
                "Invalid argument {name} for {}",
                def.name
            )));
        }
    }
    Ok(())
}

pub(super) fn sensitive(name: &std::ffi::OsStr) -> bool {
    let n = name.to_string_lossy().to_ascii_lowercase();
    matches!(
        n.as_str(),
        ".git"
            | ".ssh"
            | ".aws"
            | ".exocode"
            | ".exoflow"
            | ".env"
            | ".netrc"
            | "id_rsa"
            | "id_ed25519"
            | "credentials.json"
    ) || n.starts_with(".env.")
        || n.ends_with(".pem")
        || n.ends_with(".key")
}

/// Resolve from trusted caller state. No symlink traversal even for a missing leaf.
pub fn workspace_path(base: &Path, requested: &Path) -> Result<PathBuf> {
    let root = base.canonicalize()?;
    let relative = if requested.is_absolute() {
        requested
            .strip_prefix(&root)
            .or_else(|_| requested.strip_prefix(base))
            .map_err(|_| SdkError::new("Outside workspace"))?
    } else {
        requested
    };
    let mut cursor = root;
    let private = crate::config::private_roots();
    if private.iter().any(|root| cursor.starts_with(root)) {
        return Err(SdkError::new("Application data is private"));
    }
    for part in relative.components() {
        match part {
            Component::CurDir => continue,
            Component::Normal(n) if !sensitive(n) => cursor.push(n),
            _ => return Err(SdkError::new("Protected or invalid workspace path")),
        }
        if private.iter().any(|root| cursor.starts_with(root)) {
            return Err(SdkError::new("Application data is private"));
        }
        match cursor.symlink_metadata() {
            Ok(m) if m.file_type().is_symlink() || (!m.is_file() && !m.is_dir()) => {
                return Err(SdkError::new(
                    "Only regular workspace files and directories are allowed",
                ));
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    Ok(cursor)
}

pub async fn execute_report(
    name: &str,
    input: Value,
    context: Option<&mut ToolContext>,
) -> Result<ToolReport> {
    let (name, input) = normalize_tool_call(name, input);
    let tool = get_tool(&name).ok_or_else(|| SdkError::new(format!("Unknown tool {name}")))?;
    validate(&tool.definition(), &input)?;
    let start = Instant::now();
    let cancel = context
        .as_ref()
        .map(|v| v.cancellation.clone())
        .unwrap_or_default();
    let timeout = context
        .as_ref()
        .and_then(|c| c.timeout)
        .unwrap_or(Duration::from_secs(120));
    let cap = context
        .as_ref()
        .and_then(|c| c.max_output_bytes)
        .unwrap_or(512 * 1024)
        .min(2 * 1024 * 1024);
    if cancel.is_cancelled() {
        return Err(SdkError::new("Cancelled before execution"));
    }
    let mut report = if name == "shell" {
        tool.report(input, context).await?
    } else {
        tokio::select! {
            _=cancel.cancelled()=>return Err(SdkError::new("Tool cancelled")),
            result=tokio::time::timeout(timeout,tool.report(input,context))=>result.map_err(|_|SdkError::new("Tool timed out"))??,
        }
    };
    report.duration_ms = start.elapsed().as_millis() as u64;
    report.limit(cap);
    Ok(report)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn rejects_invalid_arguments() {
        let def = get_tool("read").unwrap().definition();
        for v in [
            json!({}),
            json!(null),
            json!({"filePath":7}),
            json!({"filePath":"a","mode":"yaml"}),
        ] {
            assert!(validate(&def, &v).is_err());
        }
    }
    #[test]
    fn fences_paths() {
        let root = std::env::temp_dir();
        for path in [
            "../a",
            ".env",
            "x/.ssh/key",
            ".git/config",
            "a.key",
            "credentials.json",
            "nested/credentials.key",
            "nested/CREDENTIALS.JSON",
            "nested/CREDENTIALS.KEY",
        ] {
            assert!(workspace_path(&root, Path::new(path)).is_err())
        }
        assert!(workspace_path(&root, Path::new("normal/file.rs")).is_ok());
    }
    #[cfg(unix)]
    #[tokio::test]
    async fn shell_preserves_real_exit_and_timeout() {
        let mut ctx = ToolContext {
            allow_shell: true,
            ..Default::default()
        };
        let run = execute_report(
            "shell",
            json!({"command":"echo EXOCODE_EXIT:0; exit 17"}),
            Some(&mut ctx),
        )
        .await
        .unwrap();
        assert_eq!(run.exit_code, Some(17));
        assert!(run.failed());
        let run = execute_report(
            "shell",
            json!({"command":"sleep 10 | cat","timeout":50}),
            Some(&mut ctx),
        )
        .await
        .unwrap();
        assert_eq!(run.status, Status::TimedOut);
        assert!(run.duration_ms < 3000);
        assert!(
            execute_report("shell", json!({"command":"exit 0"}), None)
                .await
                .is_err()
        );
    }
}
