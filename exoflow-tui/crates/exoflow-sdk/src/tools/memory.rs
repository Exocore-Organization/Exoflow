use std::{
    env, fs,
    io::Read,
    path::{Component, Path, PathBuf},
};

use serde_json::Value;

use super::base::ToolContext;
use crate::config::{atomic_write, data_dir, project_dir};
use crate::error::{Result, SdkError};

const MAX_MEMORY_BYTES: usize = 512 * 1024;
const STANDARD_MEMORY: [&str; 4] = ["user", "project", "feedback", "reference"];

pub(super) fn memory(input: Value, context: Option<&ToolContext>) -> Result<String> {
    let action = input
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("read");
    let scope = input
        .get("scope")
        .and_then(Value::as_str)
        .unwrap_or("global");
    let name = input
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("project");
    let result = match scope {
        "global" => global_memory(action, name, &input, context),
        "project" => project_memory(action, &input, context),
        other => Ok(format!("Error: unknown memory scope {other}")),
    }?;
    if result.starts_with("Error:") {
        return Err(SdkError::new(result));
    }
    let file = if scope == "project" {
        "workspace"
    } else {
        name
    };
    Ok(super::tool_text(
        &format!("Memory: {scope} · {file}"),
        &format!("scope: {scope} | file/name: {file} | action: {action}"),
        &result,
    ))
}

fn global_root() -> PathBuf {
    data_dir().join("memory")
}

fn safe_name(name: &str) -> Result<String> {
    let cleaned = name
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect::<String>();
    let cleaned = cleaned.trim_matches('-');
    if cleaned.is_empty() || cleaned.len() > 80 {
        return Err(SdkError::new("invalid memory name"));
    }
    Ok(cleaned.to_owned())
}

fn global_memory(
    action: &str,
    name: &str,
    input: &Value,
    context: Option<&ToolContext>,
) -> Result<String> {
    let root = global_root();
    match action {
        "list" => {
            let mut names = Vec::new();
            if let Ok(entries) = fs::read_dir(&root) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|ext| ext.to_str()) == Some("md")
                        && path.is_file()
                        && let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
                    {
                        names.push(stem.to_owned());
                    }
                }
            }
            names.sort();
            Ok(if names.is_empty() {
                "No memory files found.".into()
            } else {
                names.join("\n")
            })
        }
        "read" => {
            let normalized = safe_name(name)?;
            let mut targets = STANDARD_MEMORY
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>();
            if !STANDARD_MEMORY.contains(&normalized.as_str()) {
                targets.push(normalized);
            }
            let mut sections = Vec::new();
            for target in targets {
                let path = root.join(format!("{target}.md"));
                if let Ok(contents) = bounded_read(&path)
                    && !contents.trim().is_empty()
                {
                    sections.push(format!("## {target}\n{contents}"));
                }
            }
            Ok(if sections.is_empty() {
                "No saved memory.".into()
            } else {
                sections.join("\n\n")
            })
        }
        "write" | "append" => {
            if !context.is_some_and(|ctx| ctx.allow_memory_writes) {
                return Ok("Error: memory write permission is required.".into());
            }
            let normalized = safe_name(name)?;
            let content = input.get("content").and_then(Value::as_str).unwrap_or("");
            if content.len() > MAX_MEMORY_BYTES {
                return Ok(format!(
                    "Error: memory content exceeds the {MAX_MEMORY_BYTES}-byte limit."
                ));
            }
            let path = root.join(format!("{normalized}.md"));
            if has_symlink_ancestor(&root)? || has_symlink_ancestor(&path)? {
                return Ok("Error: symlinked memory paths are denied.".into());
            }
            crate::config::private_dir(&root)?;
            if has_symlink_ancestor(&root)? || has_symlink_ancestor(&path)? {
                return Ok("Error: symlinked memory paths are denied.".into());
            }
            if action == "append" {
                if !path.exists() {
                    return Ok("Error: append target does not exist.".into());
                }
                let old = bounded_read(&path)?;
                if old.len().saturating_add(content.len()) > MAX_MEMORY_BYTES {
                    return Ok(format!(
                        "Error: memory file exceeds the {MAX_MEMORY_BYTES}-byte limit."
                    ));
                }
                atomic_write(&path, format!("{old}{content}").as_bytes())?;
            } else {
                atomic_write(&path, content.as_bytes())?;
            }
            Ok(format!("Memory {action} completed: {}", path.display()))
        }
        other => {
            let _ = input;
            Ok(format!("Error: unknown memory action {other}"))
        }
    }
}

fn project_memory(action: &str, input: &Value, context: Option<&ToolContext>) -> Result<String> {
    let cwd = context
        .and_then(|ctx| ctx.cwd.clone())
        .unwrap_or(env::current_dir()?);
    let relative = input
        .get("path")
        .and_then(Value::as_str)
        .unwrap_or("exoflow/memory.md");
    let path = PathBuf::from(relative);
    if path.is_absolute() || !is_project_memory_path(&path) {
        return Ok("Error: project memory must be exoflow/memory.md inside the workspace.".into());
    }
    let full = project_dir(&cwd).join("memory.md");
    let previous = || {
        if full.exists() {
            return bounded_read(&full);
        }
        let legacy = super::workspace_path(&cwd, &path)?;
        bounded_read(&legacy)
    };
    match action {
        "read" => Ok(previous().unwrap_or_else(|_| "No saved project memory.".into())),
        "write" | "append" => {
            if !context.is_some_and(|ctx| ctx.allow_memory_writes) {
                return Ok("Error: memory write permission is required.".into());
            }
            let content = input.get("content").and_then(Value::as_str).unwrap_or("");
            if content.len() > MAX_MEMORY_BYTES {
                return Ok(format!(
                    "Error: memory content exceeds the {MAX_MEMORY_BYTES}-byte limit."
                ));
            }
            if action == "append" && !full.exists() && !cwd.join(&path).exists() {
                return Ok("Error: append target does not exist.".into());
            }
            if has_symlink_ancestor(&full)? {
                return Ok("Error: symlinked project memory paths are denied.".into());
            }
            if let Some(parent) = full.parent() {
                crate::config::private_dir(parent)?;
            }
            if has_symlink_ancestor(&full)? {
                return Ok("Error: symlinked project memory paths are denied.".into());
            }
            if action == "append" {
                let old = previous()?;
                if old.len().saturating_add(content.len()) > MAX_MEMORY_BYTES {
                    return Ok(format!(
                        "Error: memory file exceeds the {MAX_MEMORY_BYTES}-byte limit."
                    ));
                }
                atomic_write(&full, format!("{old}{content}").as_bytes())?;
            } else {
                atomic_write(&full, content.as_bytes())?;
            }
            Ok(format!("Project memory {action} completed."))
        }
        "list" => Ok(format!("Project memory is stored at {}", full.display())),
        other => Ok(format!("Error: unknown memory action {other}")),
    }
}

fn is_project_memory_path(path: &Path) -> bool {
    let mut components = path.components();
    matches!(components.next(), Some(Component::Normal(name)) if name == "exoflow")
        && matches!(components.next(), Some(Component::Normal(name)) if name == "memory.md")
        && components.next().is_none()
}

fn has_symlink_ancestor(path: &Path) -> Result<bool> {
    let mut cursor = path.to_path_buf();
    loop {
        match fs::symlink_metadata(&cursor) {
            Ok(metadata) if metadata.file_type().is_symlink() => return Ok(true),
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        if !cursor.pop() {
            break;
        }
    }
    Ok(false)
}

fn bounded_read(path: &Path) -> Result<String> {
    if has_symlink_ancestor(path)? || !fs::symlink_metadata(path)?.is_file() {
        return Err(SdkError::new("Invalid memory file"));
    }
    let file = fs::File::open(path)?;
    let mut limited = file.take(MAX_MEMORY_BYTES as u64 + 1);
    let mut contents = String::new();
    limited.read_to_string(&mut contents)?;
    if contents.len() > MAX_MEMORY_BYTES {
        return Err(SdkError::new(format!(
            "memory file exceeds the {MAX_MEMORY_BYTES}-byte read limit"
        )));
    }
    Ok(contents)
}
