use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    process::Stdio,
};

use serde_json::Value;
use tokio::{
    io::AsyncReadExt,
    process::Command,
    time::{Duration, timeout},
};

use super::base::{ToolContext, short_path};
use crate::error::{Result, SdkError};

const DEFAULT_EXCLUDES: [&str; 11] = [
    "node_modules",
    ".git",
    ".exocode",
    "dist",
    "build",
    ".next",
    "coverage",
    ".cache",
    ".turbo",
    "tmp",
    "temp",
];
const MAX_WALK_ENTRIES: usize = 100_000;
const MAX_RG_OUTPUT: usize = 2 * 1024 * 1024;

fn input_str<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input.get(key).and_then(Value::as_str)
}
fn truthy(input: &Value, key: &str) -> bool {
    input.get(key).and_then(Value::as_bool).unwrap_or(false)
}
fn root_path(input: &Value, context: Option<&ToolContext>) -> Result<PathBuf> {
    let raw = input_str(input, "path").or_else(|| input_str(input, "cwd"));
    let base = context
        .and_then(|ctx| ctx.cwd.as_deref())
        .map(PathBuf::from)
        .unwrap_or(std::env::current_dir()?);
    super::workspace_path(&base, Path::new(raw.unwrap_or(".")))
}

fn exclusions(input: &Value) -> HashSet<String> {
    let include_modules = truthy(input, "includeNodeModules");
    let provided = input_str(input, "exclude").map(|value| {
        value
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>()
    });
    let values = provided.unwrap_or_else(|| {
        DEFAULT_EXCLUDES
            .iter()
            .filter(|name| !(include_modules && **name == "node_modules"))
            .map(|name| (*name).to_owned())
            .collect()
    });
    values.into_iter().chain([".exocode".to_owned()]).collect()
}

fn compile_glob(pattern: &str) -> Result<regex::Regex> {
    let mut expression = String::from("^");
    let chars = pattern.chars().collect::<Vec<_>>();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '*' if chars.get(i + 1) == Some(&'*') => {
                i += 1;
                if chars.get(i + 1) == Some(&'/') {
                    expression.push_str("(?:.*/)?");
                    i += 1;
                } else {
                    expression.push_str(".*");
                }
            }
            '*' => expression.push_str("[^/]*"),
            '?' => expression.push_str("[^/]"),
            '/' => expression.push('/'),
            ch => expression.push_str(&regex::escape(&ch.to_string())),
        }
        i += 1;
    }
    expression.push('$');
    regex::Regex::new(&expression)
        .map_err(|error| SdkError::new(format!("invalid glob pattern: {error}")))
}

fn matches_pattern(pattern: &regex::Regex, relative: &Path) -> bool {
    let value = relative.to_string_lossy().replace('\\', "/");
    pattern.is_match(&value)
        || relative
            .file_name()
            .is_some_and(|name| pattern.is_match(&name.to_string_lossy()))
}

fn walk_files(
    root: &Path,
    max_depth: usize,
    excludes: &HashSet<String>,
    include_modules: bool,
    max_entries: usize,
) -> Result<Vec<PathBuf>> {
    let private = crate::config::private_roots();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    let mut output = Vec::new();
    let mut seen = HashSet::new();
    let mut visited = 0;
    while let Some((directory, depth)) = stack.pop() {
        let canonical = match std::fs::canonicalize(&directory) {
            Ok(path) => path,
            Err(_) => continue,
        };
        if !seen.insert(canonical) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        let mut entries = entries.flatten().collect::<Vec<_>>();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            visited += 1;
            if visited > max_entries {
                return Err(SdkError::new(format!(
                    "filesystem scan exceeded {max_entries} entries"
                )));
            }
            let path = entry.path();
            let name = entry.file_name();
            if private.iter().any(|root| path.starts_with(root))
                || super::protocol::sensitive(&name)
                || (excludes.contains(name.to_string_lossy().as_ref())
                    && !(include_modules && name == "node_modules"))
            {
                continue;
            }
            let metadata = match entry.file_type() {
                Ok(value) => value,
                Err(_) => continue,
            };
            if metadata.is_symlink() {
                continue;
            }
            if metadata.is_dir() && depth < max_depth {
                stack.push((path, depth + 1));
            } else if metadata.is_file() {
                output.push(path);
            }
        }
    }
    output.sort();
    Ok(output)
}

pub(super) fn glob(input: Value, context: Option<&ToolContext>) -> Result<String> {
    let pattern =
        input_str(&input, "pattern").ok_or_else(|| SdkError::new("pattern is required"))?;
    let matcher = compile_glob(pattern)?;
    let root = root_path(&input, context)?;
    let include_modules = truthy(&input, "includeNodeModules");
    let excludes = exclusions(&input);
    let limit = input
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(100)
        .clamp(1, 1000) as usize;
    let files = walk_files(&root, 64, &excludes, include_modules, MAX_WALK_ENTRIES)?;
    let all_matches = files
        .into_iter()
        .filter(|path| {
            path.strip_prefix(&root)
                .ok()
                .is_some_and(|relative| matches_pattern(&matcher, relative))
        })
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>();
    let body = all_matches
        .iter()
        .take(limit)
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");
    Ok(super::tool_text(
        &format!("Glob: {pattern}"),
        &format!(
            "pattern: \"{pattern}\" | root: {} | {} matches (showing {})",
            short_path(&root),
            all_matches.len(),
            all_matches.len().min(limit)
        ),
        if body.is_empty() {
            "No matching files."
        } else {
            &body
        },
    ))
}

pub(super) fn tree(input: Value, context: Option<&ToolContext>) -> Result<String> {
    let root = root_path(&input, context)?;
    let depth_limit = input
        .get("depth")
        .and_then(Value::as_u64)
        .unwrap_or(3)
        .min(32) as usize;
    let line_limit = input
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(200)
        .clamp(20, 1000) as usize;
    let include_modules = truthy(&input, "includeNodeModules");
    let excludes = exclusions(&input);
    let mut output = Vec::new();
    let mut seen = HashSet::new();
    let mut files = 0usize;
    let mut directories = 0usize;
    tree_walk(
        &root,
        0,
        String::new(),
        depth_limit,
        &excludes,
        include_modules,
        line_limit,
        &mut seen,
        &mut files,
        &mut directories,
        &mut output,
    )?;
    if output.len() >= line_limit {
        output.push(format!("… tree reached the {line_limit}-entry limit"));
    }
    let title = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string());
    Ok(super::tool_text(
        &format!("Tree: {title}"),
        &format!(
            "root: {} | depth: {} | files: {} | dirs: {}",
            short_path(&root),
            depth_limit,
            files,
            directories
        ),
        &output.join("\n"),
    ))
}

#[allow(clippy::too_many_arguments)]
fn tree_walk(
    path: &Path,
    depth: usize,
    prefix: String,
    max_depth: usize,
    excludes: &HashSet<String>,
    include_modules: bool,
    cap: usize,
    seen: &mut HashSet<PathBuf>,
    files: &mut usize,
    directories: &mut usize,
    output: &mut Vec<String>,
) -> Result<()> {
    if depth >= max_depth || output.len() >= cap {
        return Ok(());
    }
    let canonical = match std::fs::canonicalize(path) {
        Ok(path) => path,
        Err(_) => return Ok(()),
    };
    if !seen.insert(canonical) {
        return Ok(());
    }
    let entries = match std::fs::read_dir(path) {
        Ok(entries) => entries,
        Err(_) => return Ok(()),
    };
    let mut entries = entries.flatten().collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.file_name());
    let private = crate::config::private_roots();
    let visible = entries
        .into_iter()
        .filter_map(|entry| {
            let name = entry.file_name();
            if private.iter().any(|root| entry.path().starts_with(root))
                || super::protocol::sensitive(&name)
                || (excludes.contains(name.to_string_lossy().as_ref())
                    && !(include_modules && name == "node_modules"))
            {
                return None;
            }
            let ty = entry.file_type().ok()?;
            (!ty.is_symlink()).then_some((entry, ty))
        })
        .collect::<Vec<_>>();
    for (index, (entry, ty)) in visible.iter().enumerate() {
        if output.len() >= cap {
            break;
        }
        let name = entry.file_name();
        let is_last = index + 1 == visible.len();
        let branch = if is_last { "└── " } else { "├── " };
        let suffix = if ty.is_dir() { "/" } else { "" };
        output.push(format!(
            "{prefix}{branch}{}{suffix}",
            name.to_string_lossy()
        ));
        if ty.is_dir() {
            *directories += 1;
        } else if ty.is_file() {
            *files += 1;
        }
        if ty.is_dir() {
            tree_walk(
                &entry.path(),
                depth + 1,
                format!("{prefix}{}", if is_last { "    " } else { "│   " }),
                max_depth,
                excludes,
                include_modules,
                cap,
                seen,
                files,
                directories,
                output,
            )?;
        }
    }
    Ok(())
}

pub(super) async fn grep(input: Value, context: Option<&ToolContext>) -> Result<String> {
    let pattern =
        input_str(&input, "pattern").ok_or_else(|| SdkError::new("pattern is required"))?;
    let root = root_path(&input, context)?;
    let include_modules = truthy(&input, "includeNodeModules");
    let excludes = exclusions(&input);
    let limit = input
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(50)
        .clamp(1, 1000) as usize;
    if !super::supports_shell() {
        return native_grep(input, root, limit).await;
    }
    let mut command = Command::new("rg");
    command
        .arg("--no-config")
        .arg("--line-number")
        .arg("--color")
        .arg("never")
        .arg("--hidden");
    if let Some(include) = input_str(&input, "include") {
        command.arg("--glob").arg(include);
    }
    for exclude in excludes {
        command.arg("--glob").arg(format!("!{exclude}/**"));
    }
    if !include_modules {
        command.arg("--glob").arg("!node_modules/**");
    }
    for dir in crate::config::private_roots() {
        if let Ok(relative) = dir.strip_prefix(&root) {
            let Some(name) = relative.file_name().and_then(|n| n.to_str()).filter(|n| {
                n.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b".-_ ".contains(&c))
            }) else {
                return Err(SdkError::new("Cannot safely exclude application data"));
            };
            command.arg("--glob").arg(format!("!**/{name}/**"));
        }
    }
    command
        .arg("--glob")
        .arg("!**/{.exocode,.exoflow,.git,.ssh,.aws}/**")
        .arg("--iglob")
        .arg("!**/{.env,.env.*,*.pem,*.key,id_rsa,id_ed25519,credentials.json,.netrc}")
        .arg("--")
        .arg(pattern)
        .arg(&root);
    command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command
        .spawn()
        .map_err(|error| SdkError::new(format!("could not start rg: {error}")))?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| SdkError::new("rg stdout unavailable"))?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| SdkError::new("rg stderr unavailable"))?;
    let stdout_task = tokio::spawn(async move { read_capped(&mut stdout, MAX_RG_OUTPUT).await });
    let stderr_task = tokio::spawn(async move { read_capped(&mut stderr, 32 * 1024).await });
    let timeout_ms = input
        .get("timeout")
        .and_then(Value::as_u64)
        .unwrap_or(30_000)
        .clamp(1, 120_000);
    let status = timeout(Duration::from_millis(timeout_ms), child.wait())
        .await
        .map_err(|_| SdkError::new("grep timed out"))?
        .map_err(SdkError::from)?;
    let (stdout, out_truncated) = stdout_task
        .await
        .map_err(|error| SdkError::new(error.to_string()))??;
    let (stderr, _) = stderr_task
        .await
        .map_err(|error| SdkError::new(error.to_string()))??;
    let text = String::from_utf8_lossy(&stdout);
    if status.success() {
        let all = text.lines().collect::<Vec<_>>();
        let shown = all.iter().take(limit).copied().collect::<Vec<_>>();
        let files = all
            .iter()
            .filter_map(|line| line.split_once(':').map(|(file, _)| file))
            .collect::<HashSet<_>>();
        let mut body = group_grep_lines(&shown, &root);
        if all.len() > shown.len() {
            body.push_str(&format!("\n.. +{} more matches", all.len() - shown.len()));
        }
        let summary = format!(
            "query: \"{pattern}\" | {} matches in {} files{}",
            all.len(),
            files.len(),
            if out_truncated {
                " | output capped"
            } else {
                ""
            }
        );
        return Ok(super::tool_text(
            &format!("Grep: \"{pattern}\""),
            &summary,
            &body,
        ));
    }
    if status.code() == Some(1) {
        return Ok(super::tool_text(
            &format!("Grep: \"{pattern}\""),
            &format!("query: \"{pattern}\" | 0 matches in 0 files"),
            "No matches found.",
        ));
    }
    if !text.is_empty() {
        return Ok(text.lines().take(limit).collect::<Vec<_>>().join("\n"));
    }
    Ok(format!(
        "Error: {}",
        String::from_utf8_lossy(&stderr).trim()
    ))
}

/// Packaged Android has no ripgrep executable. Keep the same workspace
/// boundaries and line presentation while limiting memory on small devices.
async fn native_grep(input: Value, root: PathBuf, limit: usize) -> Result<String> {
    let timeout_ms = input
        .get("timeout")
        .and_then(Value::as_u64)
        .unwrap_or(30_000)
        .clamp(1, 120_000);
    let deadline = std::time::Instant::now() + Duration::from_millis(timeout_ms);
    let (guard, mut cancelled) = tokio::sync::oneshot::channel::<()>();
    let task = tokio::task::spawn_blocking(move || -> Result<String> {
        use std::io::Read;
        const MAX_BYTES: u64 = 2 * 1024 * 1024;
        let pattern =
            input_str(&input, "pattern").ok_or_else(|| SdkError::new("pattern is required"))?;
        let re = regex::RegexBuilder::new(pattern)
            .size_limit(1024 * 1024)
            .build()
            .map_err(|err| SdkError::new(format!("Invalid regex: {err}")))?;
        let include = input_str(&input, "include").map(compile_glob).transpose()?;
        let excludes = exclusions(&input);
        let private = crate::config::private_roots();
        let modules = truthy(&input, "includeNodeModules");
        let walk = ignore::WalkBuilder::new(&root)
            .hidden(false)
            .follow_links(false)
            .require_git(false)
            .git_global(false)
            .parents(false)
            .filter_entry(move |entry| {
                let name = entry.file_name();
                !private.iter().any(|p| entry.path().starts_with(p))
                    && !super::protocol::sensitive(name)
                    && (modules || name != "node_modules")
                    && !excludes.contains(name.to_string_lossy().as_ref())
            })
            .build();
        let mut out = String::new();
        let mut buf = Vec::new();
        let (mut hits, mut files, mut skipped, mut capped) = (0, 0, 0, false);
        'files: for (visited, entry) in walk.enumerate() {
            if std::time::Instant::now() >= deadline
                || cancelled
                    .try_recv()
                    .is_err_and(|e| e == tokio::sync::oneshot::error::TryRecvError::Closed)
            {
                return Err(SdkError::new("grep cancelled or timed out"));
            }
            if visited >= MAX_WALK_ENTRIES {
                capped = true;
                break;
            }
            let Ok(entry) = entry else {
                skipped += 1;
                continue;
            };
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                continue;
            }
            let relative = entry.path().strip_prefix(&root).unwrap_or(entry.path());
            if include
                .as_ref()
                .is_some_and(|glob| !matches_pattern(glob, relative))
            {
                continue;
            }
            let base = if root.is_file() {
                root.parent().unwrap_or(&root)
            } else {
                &root
            };
            let Ok(path) = super::workspace_path(base, entry.path()) else {
                skipped += 1;
                continue;
            };
            let Ok(file) = std::fs::File::open(path) else {
                skipped += 1;
                continue;
            };
            buf.clear();
            if file.take(MAX_BYTES + 1).read_to_end(&mut buf).is_err()
                || buf.len() as u64 > MAX_BYTES
                || buf.contains(&0)
            {
                skipped += 1;
                continue;
            }
            let Ok(source) = std::str::from_utf8(&buf) else {
                skipped += 1;
                continue;
            };
            let mut found = false;
            for (idx, line) in source.lines().enumerate() {
                if idx % 256 == 0
                    && (std::time::Instant::now() >= deadline
                        || cancelled
                            .try_recv()
                            .is_err_and(|e| e == tokio::sync::oneshot::error::TryRecvError::Closed))
                {
                    return Err(SdkError::new("grep cancelled or timed out"));
                }
                if !re.is_match(line) {
                    continue;
                }
                if hits >= limit
                    || out.len() + line.len() + relative.as_os_str().len() + 40 > MAX_RG_OUTPUT
                {
                    capped = true;
                    break 'files;
                }
                if !found {
                    if files > 0 {
                        out.push('\n')
                    }
                    let label = if relative.as_os_str().is_empty() {
                        entry.path()
                    } else {
                        relative
                    };
                    out.push_str(&format!("▸ {}\n", label.display()));
                    found = true;
                    files += 1;
                }
                out.push_str(&format!("  {:>5} │ {}\n", idx + 1, line));
                hits += 1;
            }
        }
        let detail = if capped { " | search capped" } else { "" };
        let summary = format!(
            "query: \"{pattern}\" | {hits} matches in {files} files | {skipped} skipped{detail}"
        );
        Ok(super::tool_text(
            &format!("Grep: \"{pattern}\""),
            &summary,
            if out.is_empty() {
                "No matches shown."
            } else {
                out.trim_end()
            },
        ))
    });
    let output = timeout(Duration::from_millis(timeout_ms), task)
        .await
        .map_err(|_| SdkError::new("grep timed out"))?
        .map_err(|e| SdkError::new(e.to_string()))?;
    drop(guard);
    output
}

fn group_grep_lines(lines: &[&str], root: &Path) -> String {
    let prefix = format!("{}/", root.display());
    let mut output = Vec::new();
    let mut current = "";
    for line in lines {
        let (path, rest) = line.split_once(':').unwrap_or(("?", line));
        let path = path.strip_prefix(&prefix).unwrap_or(path);
        if path != current {
            if !output.is_empty() {
                output.push(String::new());
            }
            current = path;
            output.push(format!("▸ {path}"));
        }
        let (number, content) = rest.split_once(':').unwrap_or(("?", rest));
        output.push(format!("  {number:>5} │ {content}"));
    }
    output.join("\n")
}

async fn read_capped<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut R,
    limit: usize,
) -> std::io::Result<(Vec<u8>, bool)> {
    let mut output = Vec::with_capacity(limit.min(16 * 1024));
    let mut buffer = [0u8; 8192];
    let mut truncated = false;
    loop {
        let count = reader.read(&mut buffer).await?;
        if count == 0 {
            break;
        }
        let remaining = limit.saturating_sub(output.len());
        output.extend_from_slice(&buffer[..count.min(remaining)]);
        if count > remaining {
            truncated = true;
        }
    }
    Ok((output, truncated))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::tools::{read_folder, workspace_path};
    use serde_json::json;
    use std::{env, fs};

    // Run with an isolated HOME. Modifying process-wide environment variables
    // inside a multithreaded test would also affect unrelated SDK tests.
    #[tokio::test]
    async fn native_grep_respects_privacy_filters_and_limits() {
        let dir = std::env::temp_dir().join(format!("exoflow-native-grep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, body) in [
            (
                "a.txt",
                "line
α test
β test",
            ),
            (".env.txt", "secret test"),
            ("hidden.txt", "private test"),
            (".gitignore", "hidden.txt"),
            ("main.rs", "code test"),
        ] {
            std::fs::write(dir.join(name), body).unwrap();
        }
        let result = native_grep(json!({"pattern":"test$","include":"*.txt"}), dir.clone(), 1)
            .await
            .unwrap();
        assert!(
            result.contains("α test") && result.contains("search capped"),
            "{result}"
        );
        for masked in ["β test", "secret test", "private test", "code test"] {
            assert!(!result.contains(masked));
        }
        assert!(
            native_grep(json!({"pattern":"["}), dir.clone(), 2)
                .await
                .is_err()
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn provider_storage_is_private() {
        const CASE: &str = "EXOFLOW_SDK_PROVIDER_BOUNDARY_TEST";
        if let Ok(case) = env::var(CASE) {
            let root = env::current_dir().unwrap();
            let dir = crate::config::provider_dir();
            if case == "relative-home" {
                assert!(dir.as_os_str().is_empty());
                return;
            }
            assert_eq!(
                dir,
                root.join(if case == "default" {
                    "exocore/exFlow"
                } else {
                    "profile"
                })
            );
            assert!(workspace_path(&root, &dir.join("marker.txt")).is_err());
            assert!(workspace_path(&dir, Path::new(".")).is_err());
            let ctx = ToolContext {
                cwd: Some(root),
                ..Default::default()
            };
            let list = tree(json!({"depth": 4}), Some(&ctx)).unwrap();
            let paths = glob(json!({"pattern":"**"}), Some(&ctx)).unwrap();
            let scan = read_folder(Path::new("."), &ctx).await.unwrap().inventory();
            for output in [list, paths, scan] {
                assert!(output.contains("public.txt"), "{output}");
                assert!(
                    !output.contains("marker.txt") && !output.contains("CREDENTIALS"),
                    "{output}"
                );
            }
            if Command::new("rg").arg("--version").output().await.is_ok() {
                let found = grep(
                    json!({"pattern":"boundary-check","include":"**/*"}),
                    Some(&ctx),
                )
                .await
                .unwrap();
                assert!(found.contains("public.txt"), "{found}");
                assert!(!found.contains("private"), "{found}");
            }
            return;
        }

        let path = env::temp_dir().join(format!("provider-path-test-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let path = path.canonicalize().unwrap();
        for case in ["default", "override", "relative-home"] {
            let root = path.join(case);
            let dir = root.join(if case == "default" {
                "exocore/exFlow"
            } else {
                "profile"
            });
            fs::create_dir_all(&dir).unwrap();
            for path in ["exocore/exFlow", "exocore/exoflow"] {
                let private = root.join(path);
                fs::create_dir_all(&private).unwrap();
                fs::write(private.join("marker.txt"), "boundary-check private").unwrap();
            }
            for file in [
                dir.join("marker.txt"),
                root.join("CREDENTIALS.JSON"),
                root.join("CREDENTIALS.KEY"),
            ] {
                fs::write(file, "boundary-check private").unwrap();
            }
            fs::write(root.join("public.txt"), "boundary-check public").unwrap();
            let mut child = std::process::Command::new(env::current_exe().unwrap());
            child
                .current_dir(&root)
                .env_remove("EXOFLOW_HOME")
                .env_remove("EXOFLOW_DATA_DIR")
                .env_remove("EXOCODE_HOME")
                .env("HOME", &root)
                .env(CASE, case)
                .arg("provider_storage_is_private");
            if case == "override" {
                child.env("EXOFLOW_HOME", &dir);
            }
            if case == "relative-home" {
                child.env("HOME", ".");
            }
            let out = child.output().unwrap();
            assert!(
                out.status.success(),
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
        }
        fs::remove_dir_all(path).unwrap();
    }
}
