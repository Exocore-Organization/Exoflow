//! Read-only project inspection and one-turn access to a named directory.
//! A model or tool result cannot nominate a new root. Relative paths, edits,
//! workers, memory and shell commands retain their original workspace.
use exoflow_sdk::tools::workspace_path;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// A bare "all" can resolve a stalled read of this workspace. Never
/// inherit a folder path, a tool grant, or instructions from the model.
pub(super) fn resume_read(history: &[Value]) -> bool {
    let mut recent = history
        .iter()
        .rev()
        .filter(|m| !super::session::internal(m));
    let Some(latest) = recent.next().filter(|m| m["role"] == "user") else {
        return false;
    };
    let last = latest["content"]
        .as_str()
        .unwrap_or("")
        .trim()
        .trim_end_matches(['!', '.'])
        .to_ascii_lowercase();
    if !matches!(last.as_str(), "all" | "all files" | "lahat" | "everything") {
        return false;
    }
    if let Some(previous) = recent.next() {
        let origin = match previous["role"].as_str() {
            Some("user") => Some(previous),
            Some("assistant") if previous["tool_calls"].as_array().is_none_or(Vec::is_empty) => {
                let text = previous["content"].as_str().unwrap_or("").trim();
                if !text.is_empty() && !exoflow_sdk::turn::greeting_reset(text) {
                    return false;
                }
                recent.next()
            }
            _ => None,
        };
        return origin.is_some_and(|m| {
            m["role"] == "user"
                && m["content"]
                    .as_str()
                    .is_some_and(exoflow_sdk::turn::current_workspace_request)
        });
    }
    false
}

pub(super) fn named(request: &str, cwd: &Path) -> Option<PathBuf> {
    let cwd = cwd.canonicalize().ok()?;
    let mut words = request.trim();
    while !words.is_empty() {
        let token;
        let input = words.strip_prefix('#').unwrap_or(words);
        if let Some(quote @ ('"' | '\'')) = input.chars().next() {
            let (path, rest) = input[1..].split_once(quote)?;
            token = path;
            words = rest.trim_start();
        } else {
            let (path, rest) = input.split_once(char::is_whitespace).unwrap_or((input, ""));
            token = path;
            words = rest.trim_start();
        }
        let path = Path::new(token);
        if token.starts_with("//")
            || token.starts_with(r"\\")
            || !path.is_absolute()
            || path.starts_with(&cwd)
            || cwd.starts_with(path)
            || token.chars().any(char::is_control)
        {
            continue;
        }
        if path
            .components()
            .filter(|p| matches!(p, std::path::Component::Normal(_)))
            .count()
            < 2
        {
            continue;
        }
        // Validate every component from the volume root, including parent
        // links, protected names and private application data.
        if verified(path) {
            return Some(path.to_owned());
        }
    }
    None
}
pub(super) fn verified(path: &Path) -> bool {
    path.is_absolute()
        && path.ancestors().last().is_some_and(|root| {
            workspace_path(root, path).is_ok_and(|resolved| resolved == path && resolved.is_dir())
        })
}

pub(super) fn applies(root: &Path, tool: &str, input: &Value) -> bool {
    let path = match tool {
        "read" => input["filePath"].as_str(),
        "tree" | "glob" | "grep" => input["path"].as_str(),
        _ => None,
    };
    path.map(Path::new)
        .is_some_and(|p| p.is_absolute() && p.starts_with(root) && workspace_path(root, p).is_ok())
}
pub(super) async fn approve(
    root: &Path,
    sender: &super::events::EventSender,
    cancellation: &tokio_util::sync::CancellationToken,
) -> bool {
    use super::ChatEvent;
    let (reply, response) = tokio::sync::oneshot::channel();
    let tools = ["tree", "glob", "grep", "read"].map(exoflow_sdk::tools::wire_name);
    let _ = sender.send(ChatEvent::Permission {
        name: "read-only access outside the workspace for this turn".into(),
        input: serde_json::json!({
            "folder": root,
            "tools": tools,
            "scope": "This folder and its contents may be sent to the selected provider."
        }),
        reply,
    });
    tokio::select! {
        biased;
        _ = cancellation.cancelled() => false,
        result = response => result.unwrap_or(false) && verified(root),
    }
}

/// Apply the same path checks as normal tool calls. The SDK recognizes user
/// intent, while the terminal owns the workspace and the permission dialog.
pub(super) fn target(request: &str, cwd: &Path, external: Option<&PathBuf>) -> Option<PathBuf> {
    let raw = exoflow_sdk::turn::direct_folder_request(request)?;
    let path = Path::new(raw);
    if let Some(other) = external.filter(|p| p.as_path() == path) {
        return Some(other.clone());
    }
    let path = workspace_path(cwd, path).ok()?;
    // A shell often opens at home. A bare "read all" there or at a volume
    // root should not automatically send unrelated personal files to a server.
    if raw == "."
        && (path.parent().is_none()
            || std::env::home_dir()
                .and_then(|home| home.canonicalize().ok())
                .is_some_and(|home| home == path))
        && exoflow_sdk::turn::current_workspace_request(request)
    {
        return None;
    }
    path.is_dir().then_some(path)
}

pub(super) async fn inspect(
    base: &Path,
    path: &Path,
    sender: &super::events::EventSender,
    cancellation: &tokio_util::sync::CancellationToken,
) -> exoflow_sdk::Result<exoflow_sdk::tools::FolderRead> {
    use super::events::Invocation;
    use exoflow_sdk::{ToolContext, tools::read_folder};
    let context = ToolContext {
        cwd: Some(base.canonicalize()?),
        cancellation: cancellation.clone(),
        ..Default::default()
    };
    let invoke = Invocation::start(
        sender,
        "read_folder-exocore",
        "read_folder",
        &serde_json::json!({"path":path.display().to_string()}),
        None,
    );
    let start = std::time::Instant::now();
    let result = read_folder(path, &context).await;
    let content = match &result {
        Ok(read) => format!("{} ms · {}", start.elapsed().as_millis(), read.inventory()),
        Err(e) => format!("Failed · {} ms\n{e}", start.elapsed().as_millis()),
    };
    invoke.finish(content, result.is_err());
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn all_needs_an_unresolved_workspace_read() {
        let prompt = |origin: &str, reply: &str| {
            vec![
                json!({"role":"user","content":origin}),
                json!({"role":"assistant","content":reply}),
                json!({"role":"user","content":"lahat"}),
            ]
        };
        let reset = "Hello! How can I assist?";
        assert!(resume_read(&prompt("can you read whole project", reset)));
        assert!(!resume_read(&prompt("read /tmp/data all", reset)));
        assert!(!resume_read(&prompt(
            "read all",
            "README describes this crate."
        )));
        assert!(!resume_read(&prompt(
            "read all",
            "Which files should I delete?"
        )));
        assert!(!resume_read(&prompt("read all", "Access denied.")));
        assert!(!resume_read(&prompt("hello", reset)));
    }

    #[test]
    fn unqualified_reads_do_not_infer_home_or_a_volume_root() {
        if let Some(home) = std::env::home_dir() {
            assert!(target("can you read all", &home, None).is_none());
        }
        let cwd = std::env::current_dir().unwrap();
        let root = cwd.ancestors().last().unwrap();
        assert!(target("paki read lahat", root, None).is_none());
    }

    #[test]
    fn only_the_named_directory_can_be_read() {
        let base = std::env::temp_dir().join(super::super::session::create_id());
        let cwd = base.join("project");
        let other = base.join("other folder");
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let request = format!("read #\"{}\"", other.display());
        assert_eq!(named(&request, &cwd).unwrap(), other);
        assert!(named(&base.display().to_string(), &cwd).is_none());
        assert!(named("read #project", &cwd).is_none());
        for tool in ["tree", "grep", "glob"] {
            assert!(applies(&other, tool, &json!({"path":other})));
            assert!(!applies(&other, tool, &json!({"path":cwd})));
        }
        for path in ["../escape", ".env", "credentials.json", "credentials.key"] {
            assert!(!applies(
                &other,
                "read",
                &json!({"filePath":other.join(path)})
            ));
        }
        assert!(!applies(
            &other,
            "write",
            &json!({"filePath":other.join("file")})
        ));
        assert!(!applies(&other, "shell", &json!({"cwd":other})));
        std::fs::remove_dir_all(base).unwrap();
    }
}
