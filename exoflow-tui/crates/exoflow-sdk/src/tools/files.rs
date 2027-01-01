use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

use serde_json::Value;

use super::base::{ToolContext, short_path};
use crate::error::{Result, SdkError};

const MAX_READ_BYTES: u64 = 2 * 1024 * 1024;
const MAX_READ_LINES: usize = 20_000;
const MAX_WRITE_BYTES: usize = 2 * 1024 * 1024;

fn input_string<'a>(input: &'a Value, field: &str) -> Option<&'a str> {
    input.get(field).and_then(Value::as_str)
}
fn error_text(error: impl std::fmt::Display) -> String {
    format!("Error: {error}")
}

fn resolve_path(input: &Value, context: Option<&ToolContext>) -> Result<PathBuf> {
    let raw = input_string(input, "filePath")
        .or_else(|| input_string(input, "path"))
        .ok_or_else(|| SdkError::new("filePath is required"))?;
    let base = context
        .and_then(|ctx| ctx.cwd.as_deref())
        .map(PathBuf::from)
        .unwrap_or(std::env::current_dir()?);
    super::workspace_path(&base, Path::new(raw))
}

fn require_write(context: Option<&ToolContext>) -> Result<()> {
    if context.is_some_and(|ctx| ctx.allow_file_writes) {
        Ok(())
    } else {
        Err(SdkError::new(
            "File write permission is required for this tool.",
        ))
    }
}

fn bound_content(content: &str) -> Result<()> {
    if content.len() > MAX_WRITE_BYTES {
        Err(SdkError::new(format!(
            "content exceeds the {MAX_WRITE_BYTES}-byte limit"
        )))
    } else {
        Ok(())
    }
}

pub(super) fn create(input: Value, context: Option<&ToolContext>) -> Result<String> {
    let result = (|| -> Result<String> {
        require_write(context)?;
        let content =
            input_string(&input, "content").ok_or_else(|| SdkError::new("content is required"))?;
        bound_content(content)?;
        let path = resolve_path(&input, context)?;
        if path.exists() {
            return Err(SdkError::new(format!(
                "File already exists: {}",
                path.display()
            )));
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        resolve_path(&input, context)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        file.write_all(content.as_bytes())?;
        let preview = numbered_preview(content, 80);
        Ok(super::tool_text(
            &format!("Create: {}", short_path(&path)),
            &format!(
                "path: {} | action: create & write | {} bytes",
                short_path(&path),
                content.len()
            ),
            &preview,
        ))
    })();
    Ok(result.unwrap_or_else(error_text))
}

pub(super) fn edit(mut input: Value, context: Option<&ToolContext>) -> Result<String> {
    require_write(context)?;
    let path = resolve_path(&input, context)?;
    let mut text = String::new();
    fs::File::open(&path)?
        .take(MAX_READ_BYTES + 1)
        .read_to_string(&mut text)?;
    bound_content(&text)?;
    let old = input["oldText"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| SdkError::new("oldText is required"))?;
    let new = input["newText"]
        .as_str()
        .ok_or_else(|| SdkError::new("newText is required"))?;
    if text.find(old).is_none() || text.find(old) != text.rfind(old) {
        return Err(SdkError::new(
            "Expected one exact match. Read the current file and provide more context.",
        ));
    }
    input["content"] = Value::String(text.replacen(old, new, 1));
    write(input, context)
}

pub(super) fn write(input: Value, context: Option<&ToolContext>) -> Result<String> {
    let result = (|| -> Result<String> {
        require_write(context)?;
        let content =
            input_string(&input, "content").ok_or_else(|| SdkError::new("content is required"))?;
        bound_content(content)?;
        let path = resolve_path(&input, context)?;
        resolve_path(&input, context)?;
        let previous = if path.exists() {
            let mut bytes = Vec::new();
            OpenOptions::new()
                .read(true)
                .open(&path)?
                .take(MAX_READ_BYTES + 1)
                .read_to_end(&mut bytes)?;
            (bytes.len() as u64 <= MAX_READ_BYTES)
                .then(|| String::from_utf8(bytes).ok())
                .flatten()
        } else {
            None
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        resolve_path(&input, context)?;
        let permissions = fs::metadata(&path).ok().map(|m| m.permissions());
        crate::config::atomic_write(&path, content.as_bytes())?;
        if let Some(mode) = permissions {
            fs::set_permissions(&path, mode)?;
        }
        let diff = preview_diff(previous.as_deref(), content);
        Ok(super::tool_text(
            &format!("Write: {}", short_path(&path)),
            &format!(
                "path: {} | action: modify | {} bytes",
                short_path(&path),
                content.len()
            ),
            &diff,
        ))
    })();
    Ok(result.unwrap_or_else(error_text))
}

pub(super) fn read(input: Value, context: Option<&ToolContext>) -> Result<String> {
    let result = (|| -> Result<String> {
        let path = resolve_path(&input, context)?;
        let file = OpenOptions::new().read(true).open(&path)?;
        let mut limited = file.take(MAX_READ_BYTES + 1);
        let mut bytes = Vec::new();
        limited.read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_READ_BYTES {
            return Err(SdkError::new(format!(
                "file is larger than the {MAX_READ_BYTES}-byte read limit"
            )));
        }
        let contents =
            String::from_utf8(bytes).map_err(|_| SdkError::new("file is not valid UTF-8 text"))?;
        let outline_mode = input
            .get("outline")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || input_string(&input, "mode") == Some("outline");
        let lines = if outline_mode {
            outline(&path, &contents)
        } else {
            contents.lines().map(str::to_owned).collect()
        };
        let offset = input.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
        let limit = input
            .get("limit")
            .and_then(Value::as_u64)
            .map(|n| n as usize)
            .unwrap_or(MAX_READ_LINES)
            .min(MAX_READ_LINES);
        if offset >= lines.len() {
            return Ok(super::tool_text(
                &if outline_mode {
                    format!("Outline: {}", short_path(&path))
                } else {
                    format!("Read: {}", short_path(&path))
                },
                &format!("file: {} | no rows at offset {}", short_path(&path), offset),
                "",
            ));
        }
        let selected = lines
            .iter()
            .skip(offset)
            .take(limit)
            .enumerate()
            .map(|(index, line)| {
                if outline_mode {
                    format!("• {}", line.trim_start_matches("- "))
                } else {
                    format!("{:>5} │ {}", offset + index + 1, line)
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let summary = if outline_mode {
            format!(
                "file: {} | {} of {} blocks",
                short_path(&path),
                selected.lines().count(),
                lines.len()
            )
        } else {
            format!(
                "file: {} | lines {}-{} of {}",
                short_path(&path),
                offset + 1,
                offset + selected.lines().count(),
                contents.lines().count()
            )
        };
        Ok(super::tool_text(
            &if outline_mode {
                format!("Outline: {}", short_path(&path))
            } else {
                format!("Read: {}", short_path(&path))
            },
            &summary,
            &selected,
        ))
    })();
    Ok(result.unwrap_or_else(error_text))
}

fn numbered_preview(content: &str, limit: usize) -> String {
    content
        .lines()
        .take(limit)
        .enumerate()
        .map(|(index, line)| format!("{:>5} │ {line}", index + 1))
        .collect::<Vec<_>>()
        .join("\n")
}

fn preview_diff(previous: Option<&str>, current: &str) -> String {
    let old = previous.unwrap_or("");
    if old == current {
        return "No content changes.".into();
    }
    // Trim unchanged edges before allocating a bounded LCS table.
    let prefix = old
        .split_inclusive('\n')
        .zip(current.split_inclusive('\n'))
        .take_while(|(a, b)| a == b)
        .count();
    let mut left = old.split_inclusive('\n').skip(prefix).collect::<Vec<_>>();
    let mut right = current
        .split_inclusive('\n')
        .skip(prefix)
        .collect::<Vec<_>>();
    while !left.is_empty() && left.last() == right.last() {
        left.pop();
        right.pop();
    }
    let (n, m) = (left.len(), right.len());
    let mut out = format!("@@ -{},{} +{},{} @@\n", prefix + 1, n, prefix + 1, m);
    if (n + 1).saturating_mul(m + 1) > 1_000_000 {
        return format!("{out}Large change · inspect /diff for a full comparison");
    }
    let ix = |i: usize, j: usize| i * (m + 1) + j;
    let mut lcs = vec![0u32; (n + 1) * (m + 1)];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[ix(i, j)] = if left[i] == right[j] {
                1 + lcs[ix(i + 1, j + 1)]
            } else {
                lcs[ix(i + 1, j)].max(lcs[ix(i, j + 1)])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        let (sign, line) = if i < n && j < m && left[i] == right[j] {
            i += 1;
            j += 1;
            (' ', left[i - 1])
        } else if j == m || i < n && lcs[ix(i + 1, j)] >= lcs[ix(i, j + 1)] {
            i += 1;
            ('-', left[i - 1])
        } else {
            j += 1;
            ('+', right[j - 1])
        };
        out.push(sign);
        out.push_str(line);
        if !line.ends_with('\n') {
            out.push_str("\n\\ No newline at end of file\n")
        }
    }
    out
}

#[test]
fn diff_keeps_unchanged_middle_and_distant_edits() {
    let previous = "unchanged\n".repeat(100) + "a\nb\nc\n";
    let current = "unchanged\n".repeat(100) + "first\nb\nlast\n";
    let diff = preview_diff(Some(&previous), &current);
    assert_eq!(diff, "@@ -101,3 +101,3 @@\n-a\n+first\n b\n-c\n+last\n");
}

fn outline(path: &Path, contents: &str) -> Vec<String> {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let source_lines = contents.lines().collect::<Vec<_>>();
    let mut items = Vec::new();
    if extension == "json" {
        if let Ok(value) = serde_json::from_str::<Value>(contents)
            && let Some(object) = value.as_object()
        {
            items.extend(
                object
                    .keys()
                    .take(220)
                    .map(|key| format!("{key}: {}", json_kind(&object[key]))),
            );
        }
    } else if matches!(extension.as_str(), "md" | "markdown" | "mdx") {
        items.extend(
            source_lines
                .iter()
                .filter(|line| line.trim_start().starts_with('#'))
                .take(220)
                .map(|line| (*line).to_owned()),
        );
    } else {
        let patterns = [
            r"^\s*(?:import|export)\b",
            r"^\s*(?:export\s+)?(?:async\s+)?function\s+\w+",
            r"^\s*(?:export\s+)?(?:abstract\s+)?class\s+\w+",
            r"^\s*(?:export\s+)?(?:interface|type|enum)\s+\w+",
            r"^\s*(?:export\s+)?(?:const|let|var)\s+\w+",
            r"^\s*(?:app|router|server)\.(?:get|post|put|patch|delete)\s*\(",
            r"^\s*(?:describe|it|test)\s*\(",
        ];
        let compiled = patterns
            .iter()
            .filter_map(|pattern| regex::Regex::new(pattern).ok())
            .collect::<Vec<_>>();
        items.extend(
            source_lines
                .iter()
                .enumerate()
                .filter(|(_, line)| compiled.iter().any(|regex| regex.is_match(line)))
                .take(220)
                .map(|(number, line)| format!("{}: {}", number + 1, line.trim())),
        );
    }
    if items.is_empty() {
        source_lines
            .iter()
            .take(60)
            .map(|line| (*line).to_owned())
            .collect()
    } else {
        items
    }
}

fn json_kind(value: &Value) -> &'static str {
    match value {
        Value::Object(_) => "object",
        Value::Array(_) => "array",
        Value::String(_) => "string",
        Value::Number(_) => "number",
        Value::Bool(_) => "boolean",
        Value::Null => "null",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::execute_report;
    use serde_json::json;
    #[tokio::test]
    async fn exact_edits_refuse_conflicts_and_keep_existing_bytes() {
        let dir = std::env::temp_dir().join(format!("exo-edit-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("a.txt");
        fs::write(&path, "one\ntwo\ntwo\n").unwrap();
        let mut context = ToolContext {
            cwd: Some(dir.clone()),
            ..Default::default()
        };
        let mut request = json!({"filePath":"a.txt","oldText":"one","newText":"three"});
        assert!(
            execute_report("edit", request.clone(), Some(&mut context))
                .await
                .is_err()
        );
        context.allow_file_writes = true;
        execute_report("edit", request.clone(), Some(&mut context))
            .await
            .unwrap();
        request["oldText"] = json!("two");
        assert!(
            execute_report("edit", request, Some(&mut context))
                .await
                .is_err()
        );
        assert_eq!(fs::read_to_string(path).unwrap(), "three\ntwo\ntwo\n");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(std::env::temp_dir(), dir.join("escape")).unwrap();
            assert!(
                execute_report(
                    "create",
                    json!({"filePath":"escape/out","content":"denied"}),
                    Some(&mut context)
                )
                .await
                .is_err()
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
