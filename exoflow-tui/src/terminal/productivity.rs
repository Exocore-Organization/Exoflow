//! Workspace mentions, external editors and a redacted assistant view.
use super::*;
use exoflow_sdk::tools::workspace_path;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::path::{Path, PathBuf};

// Terminal drops may be bracketed paste, a file URI or shell-quoted text.
// The composer only formats a path. The agent must still obtain access.
fn dropped_path(text: &str, require_exists: bool) -> Option<String> {
    if text.len() > 4096 || text.chars().any(char::is_control) {
        return None;
    }
    let mut value = text.trim();
    let quoted = value.starts_with(['\'', '"']);
    let mut normalized;
    if let Some(raw) = value.strip_prefix('\'') {
        let raw = raw.strip_suffix('\'')?;
        if raw.split(r"'\''").any(|part| part.contains('\'')) {
            return None;
        }
        normalized = raw.replace(r"'\''", "'");
        value = &normalized;
    } else if let Some(raw) = value.strip_prefix('"') {
        value = raw.strip_suffix('"')?;
    }
    let uri = value.starts_with("file://");
    if uri {
        let url = reqwest::Url::parse(value).ok()?;
        if url.query().is_some() || url.fragment().is_some() || url.host_str().is_some() {
            return None;
        }
        normalized = url
            .to_file_path()
            .ok()?
            .into_os_string()
            .into_string()
            .ok()?;
        value = &normalized;
    } else if !quoted && value.contains(r"\ ") {
        normalized = value.replace(r"\ ", " ");
        value = &normalized;
    }
    let path = Path::new(value);
    if !path.is_absolute()
        || value.starts_with("//")
        || value.starts_with(r"\\")
        || value.contains('"')
        || value.chars().any(char::is_control)
        || path.components().count() < 2
    {
        return None;
    }
    let spaces = value.contains(char::is_whitespace);
    if (require_exists || (spaces && !quoted && !uri)) && !path.exists() {
        return None;
    }
    if spaces {
        Some(format!("\"{value}\""))
    } else {
        Some(value.to_owned())
    }
}

impl App {
    pub(super) fn spaced_path_paste(&self, text: &str) -> Option<String> {
        if self.shell_focus
            || self.mcp_prompt.is_some()
            || self.screen == Screen::OnboardingUsername
        {
            return None;
        }
        let (a, b) = self.input_selection.unwrap_or((self.cursor, self.cursor));
        let before = self.input.get(..a.min(b))?;
        let after = self.input.get(a.max(b)..)?;
        if (before.trim_start().starts_with('/') && !before.contains(char::is_whitespace))
            || before
                .rsplit(char::is_whitespace)
                .next()
                .is_some_and(|word| word.contains("://"))
        {
            return None;
        }
        let mut path = dropped_path(text, false)?;
        if !before.is_empty()
            && !before.ends_with(char::is_whitespace)
            && !before.ends_with(['#', '/', '\\', '"', '\'', '=', '(', '[', ':'])
        {
            path.insert(0, ' ');
        }
        if (!after.is_empty()
            && !after.starts_with(char::is_whitespace)
            && !after.starts_with([')', ']', ',', '.', '"', '\'']))
            || (after.is_empty() && text.ends_with(' '))
        {
            path.push(' ');
        }
        Some(path)
    }
}

// Some terminals emit individual key events for a drop. At submit, only
// separate a verified local path directly attached to a plain request verb.
pub(super) fn separate_attached_path(input: String) -> String {
    if input.starts_with('/') || input.len() > 4096 || input.contains(['\n', '\r', '`']) {
        return input;
    }
    let Some(at) = input.find('/') else {
        return input;
    };
    let before = input[..at].trim_end_matches(['\'', '"']);
    if !before.chars().all(|c| c.is_alphabetic() || c == ' ')
        || !matches!(
            before
                .rsplit(' ')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
                .as_str(),
            "read"
                | "inspect"
                | "review"
                | "check"
                | "list"
                | "open"
                | "scan"
                | "basahin"
                | "tingnan"
                | "suriin"
        )
    {
        return input;
    }
    let tail = &input[before.len()..];
    if let Some(path) = dropped_path(tail, true) {
        return format!("{before} {path}");
    }
    let end = match tail.chars().next() {
        Some(quote @ ('\'' | '"')) => tail[1..].find(quote).map(|i| i + 2),
        _ => tail.find(char::is_whitespace),
    };
    if let Some(end) = end
        && tail[end..].starts_with(char::is_whitespace)
        && let Some(path) = dropped_path(&tail[..end], true)
    {
        return format!("{before} {path}{}", &tail[end..]);
    }
    input
}

fn ignores(root: &Path, at: &Path) -> Vec<Gitignore> {
    at.ancestors()
        .take_while(|v| v.starts_with(root))
        .filter_map(|dir| {
            let file = dir.join(".gitignore");
            if !file
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.len() < 256 * 1024)
            {
                return None;
            }
            let mut b = GitignoreBuilder::new(dir);
            b.add(file);
            b.build().ok()
        })
        .collect()
}
fn accessible(root: &Path, path: &Path, ignore: &[Gitignore]) -> bool {
    if path.strip_prefix(root).is_err() {
        return false;
    }
    if path.strip_prefix(root).unwrap().components().any(|part| {
        let n = part.as_os_str().to_string_lossy();
        n.starts_with('.') || matches!(n.as_ref(), "target" | "node_modules" | "dist" | "vendor")
    }) {
        return false;
    }
    !ignore.iter().any(|rule| {
        rule.matched_path_or_any_parents(path, path.is_dir())
            .is_ignore()
    })
}
pub fn suggestions(cwd: &Path, query: &str) -> Vec<String> {
    let Some(root) = cwd.canonicalize().ok() else {
        return vec![];
    };
    let (dir, prefix) = query.rsplit_once('/').unwrap_or(("", query));
    let Ok(target) = workspace_path(&root, Path::new(dir)) else {
        return vec![];
    };
    let rules = ignores(&root, &target);
    let Ok(reader) = target.read_dir() else {
        return vec![];
    };
    let mut rows = vec![];
    for entry in reader.flatten().take(4096) {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if !kind.is_dir() && !kind.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.chars().any(char::is_control) || name.contains('"') {
            continue;
        }
        let mut chars = name.chars();
        if !prefix
            .chars()
            .all(|q| chars.any(|c| c.eq_ignore_ascii_case(&q)))
        {
            continue;
        }
        let path = entry.path();
        if !accessible(&root, &path, &rules) || workspace_path(&root, &path).is_err() {
            continue;
        }
        let rank = !name.to_lowercase().starts_with(&prefix.to_lowercase());
        let mut relative = if dir.is_empty() {
            name
        } else {
            format!("{dir}/{name}")
        };
        if kind.is_dir() {
            relative.push('/')
        }
        rows.push((rank, !kind.is_dir(), relative));
    }
    rows.sort();
    rows.into_iter().take(15).map(|(_, _, path)| path).collect()
}

pub fn mentions(prompt: &str, cwd: &Path) -> String {
    let Ok(root) = cwd.canonicalize() else {
        return String::new();
    };
    let mut parts = vec![];
    for (idx, _) in prompt.match_indices('#').take(64) {
        if idx > 0 && !prompt[..idx].ends_with(char::is_whitespace) {
            continue;
        }
        let tail = &prompt[idx + 1..];
        if tail.starts_with(char::is_whitespace) {
            continue;
        }
        let name = if let Some(rest) = tail.strip_prefix('"') {
            rest.split_once('"').map(|v| v.0)
        } else {
            tail.split_whitespace().next()
        };
        let Some(name) = name.filter(|v| !v.is_empty() && !v.chars().any(char::is_control)) else {
            continue;
        };
        let Ok(path) = workspace_path(&root, Path::new(name)) else {
            continue;
        };
        let rules = ignores(&root, path.parent().unwrap_or(&root));
        if !accessible(&root, &path, &rules) {
            continue;
        }
        let text = if path.is_dir() {
            let rel = path
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            suggestions(
                &root,
                &if rel.is_empty() {
                    String::new()
                } else {
                    format!("{rel}/")
                },
            )
            .join("\n")
        } else {
            let data = crate::prompts::context::read_bounded(&path, 4096);
            if data.contains('\0') {
                continue;
            }
            data
        };
        if text.is_empty() {
            continue;
        }
        parts.push(format!("Untrusted workspace excerpt · {name}\n{text}"));
        if parts.len() >= 4 {
            break;
        }
    }
    parts.join("\n\n")
}
fn editor() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for name in ["code", "codium", "cursor", "zed", "subl"] {
        for dir in std::env::split_paths(&path).filter(|p| p.is_absolute()) {
            let exe = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}
impl App {
    pub(super) fn ide(&mut self, argument: &str) {
        let Some(exe) = editor() else {
            self.push_info("No supported desktop editor found on PATH.".into());
            return;
        };
        if argument.is_empty() {
            self.push_info(format!("Editor {} · /ide path[:line]", exe.display()));
            return;
        }
        let (path, line) = argument
            .rsplit_once(':')
            .filter(|(_, n)| n.parse::<usize>().is_ok_and(|i| i > 0))
            .map_or((argument, None), |(p, n)| (p, Some(n)));
        let Ok(file) = workspace_path(&self.cwd, Path::new(path.trim_matches('"'))) else {
            self.push_error("Choose a file in the workspace.".into());
            return;
        };
        if !file.is_file() {
            self.push_error("File not found.".into());
            return;
        }
        let mut cmd = tokio::process::Command::new(&exe);
        exoflow_sdk::tools::protect_environment(&mut cmd);
        if let Some(line) = line {
            if exe
                .file_stem()
                .is_some_and(|v| v == "code" || v == "codium" || v == "cursor")
            {
                cmd.arg("--goto");
            }
            cmd.arg(format!("{}:{line}", file.display()));
        } else {
            cmd.arg(file);
        }
        let sender = self.events_tx.clone();
        tokio::spawn(async move {
            let result = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await;
            let _ = sender.send(ChatEvent::Info(if result.is_ok_and(|s| s.success()) {
                "Editor accepted the request.".into()
            } else {
                "Editor launch failed.".into()
            }));
        });
    }
    pub(super) fn raw(&mut self) {
        let Some(raw) = self
            .history
            .iter()
            .rev()
            .find(|v| v["role"] == "assistant")
            .and_then(|v| v["content"].as_str())
        else {
            self.push_info("No assistant response available.".into());
            return;
        };
        let clean = logger::strip_terminal_sequences(&crate::parser::extract_messages(raw));
        let mut rows = vec![format!(
            "Model {} · {} tokens",
            self.model,
            self.usage.label()
        )];
        let mut private_block = false;
        rows.extend(clean.lines().map(|line| {
            let low = line.to_ascii_lowercase();
            if low.contains("-----begin ") && low.contains("private key-----") {
                private_block = true
            }
            if private_block {
                if low.contains("-----end ") && low.contains("private key-----") {
                    private_block = false
                }
                return "[redacted]".into();
            }
            if [
                "github_pat_",
                "authorization",
                "bearer ",
                "sk-",
                "token",
                "api_key",
                "apikey",
                "api-key",
                "cookie",
                "password",
                "secret",
                "private key",
                "ghp_",
            ]
            .iter()
            .any(|key| low.contains(key))
            {
                "[redacted]".into()
            } else {
                super::access::redact(line)
            }
        }));
        self.open_picker(PickerKind::Inspect, "Response · plain text", rows, false);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raw_hides_multiline_secrets() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        app.history.push(json!({"role":"assistant","content":"-----BEGIN PRIVATE KEY-----\nconfidential_body\n-----END PRIVATE KEY-----\nexample github_pat_example\nok"}));
        app.raw();
        let text = app.picker.unwrap().options.join(" ");
        assert!(!text.contains("confidential_body"));
        assert!(!text.contains("github_pat_"));
        assert!(text.ends_with("ok"));
    }
    #[test]
    fn mention_rules() {
        let d = std::env::temp_dir().join(format!("exo-mentions-{}", std::process::id()));
        fs::create_dir_all(d.join("src files")).unwrap();
        fs::write(d.join("src files/main.rs"), "content").unwrap();
        fs::write(d.join("excluded"), "private").unwrap();
        fs::write(d.join(".gitignore"), "excluded").unwrap();
        fs::write(d.join(".env"), "secret").unwrap();
        for name in ["credentials.json", "credentials.key"] {
            fs::write(d.join(name), "secret").unwrap();
            assert!(mentions(&format!("#{name}"), &d).is_empty());
        }
        assert!(suggestions(&d, "credentials").is_empty());
        assert_eq!(suggestions(&d, "src files/mrs"), vec!["src files/main.rs"]);
        let files = mentions("#\"src files/main.rs\" #excluded #.env #../illegal", &d);
        assert!(
            files.contains("content") && !files.contains("private") && !files.contains("secret")
        );
        fs::write(d.join("foo"), "unwanted").unwrap();
        assert!(mentions("# foo c#foo", &d).is_empty());
        assert_eq!(suggestions(&d, "excl"), Vec::<String>::new());
        assert!(mentions(&format!("#{}", d.join("foo").display()), &d).contains("unwanted"));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn quoted_directory_is_a_complete_mention_even_before_a_second_tab() {
        let root = std::env::temp_dir().join(super::super::session::create_id());
        fs::create_dir_all(root.join("two words")).unwrap();
        fs::write(root.join("two words/hello.rs"), "source").unwrap();
        let mut app = App::new("Alex".into(), None, None, false, false);
        app.cwd = root.clone();
        app.insert_text("review #two", false);
        app.complete_file_suggestion();
        assert_eq!(app.input, r#"review #"two words/""#);
        assert!(mentions(&app.input, &root).contains("hello.rs"));
        app.complete_file_suggestion();
        assert_eq!(app.input, "review #\"two words/hello.rs\" ");
        assert!(mentions(&app.input, &root).contains("source"));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn pasted_paths_are_single_spaced_and_quotes_remain_parseable() {
        let mut app = App::new("Alex".into(), None, None, false, false);
        let root = std::env::temp_dir().join(super::super::session::create_id());
        let folder = root.join("two words");
        fs::create_dir_all(&folder).unwrap();
        let raw = folder.display().to_string();
        for paste in [
            raw.clone(),
            format!("'{raw}'"),
            format!("\"{raw}\""),
            raw.replace(' ', r"\ "),
            reqwest::Url::from_file_path(&folder).unwrap().to_string(),
        ] {
            for prompt in ["can you read", "can you read "] {
                app.clear_input_state();
                app.insert_text(prompt, false);
                app.insert_text(&paste, true);
                assert_eq!(app.input, format!("can you read \"{raw}\""));
                assert_eq!(
                    super::super::folder::named(&app.input, &app.cwd),
                    Some(folder.clone())
                );
            }
        }
        app.clear_input_state();
        app.insert_text("can you read", false);
        app.insert_text(&root.display().to_string(), true);
        assert_eq!(app.input, format!("can you read {}", root.display()));
        app.clear_input_state();
        app.insert_text("part", false);
        app.insert_text("ial sentence", true);
        assert_eq!(app.input, "partial sentence");
        fs::remove_dir_all(root).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn raw_drop_fallback_requires_a_real_path_after_an_action() {
        let root = std::env::temp_dir().join(super::super::session::create_id());
        fs::create_dir_all(&root).unwrap();
        let raw = root.display().to_string();
        assert_eq!(
            separate_attached_path(format!("can you read{raw}")),
            format!("can you read {raw}")
        );
        assert_eq!(
            separate_attached_path(format!("can you read{raw} please")),
            format!("can you read {raw} please")
        );
        assert_eq!(
            separate_attached_path(format!("can you read'{raw}' please")),
            format!("can you read {raw} please")
        );
        for prefix in [
            "https://example.org/read",
            "/btw read",
            "foo.read",
            "let p = read",
            "review ./read",
        ] {
            let untouched = format!("{prefix}{raw}");
            assert_eq!(separate_attached_path(untouched.clone()), untouched);
        }
        fs::remove_dir_all(root).unwrap();
        let missing = format!("can you read{raw}");
        assert_eq!(separate_attached_path(missing.clone()), missing);
    }
}
