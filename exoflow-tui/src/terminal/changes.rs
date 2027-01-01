use super::{App, ChatEvent, PickerKind};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{io::AsyncReadExt, process::Command};

async fn git(cwd: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut command = Command::new("git");
    command
        .current_dir(cwd)
        .args([
            "--no-pager",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "color.ui=false",
        ])
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    const MAX: u64 = 512 * 1024;
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut out = Vec::new();
        child
            .stdout
            .take()
            .ok_or("No Git output pipe")?
            .take(MAX + 1)
            .read_to_end(&mut out)
            .await
            .map_err(|e| e.to_string())?;
        if out.len() as u64 > MAX {
            return Err("Diff exceeds 512 KiB. Select a smaller change.".into());
        }
        if !child.wait().await.map_err(|e| e.to_string())?.success() {
            return Err("Git could not read this workspace.".into());
        }
        Ok(out)
    })
    .await
    .map_err(|_| "Git timed out".to_owned())?
}

async fn inspect(cwd: PathBuf, selected: Option<String>) -> Result<ChatEvent, String> {
    if let Some(path) = selected {
        let name = path.get(3..).ok_or("Invalid selection")?;
        let data = if path.starts_with("?? ") || path.starts_with("A  ") {
            let full = exoflow_sdk::tools::workspace_path(&cwd, Path::new(name))
                .map_err(|e| e.to_string())?;
            let f = std::fs::File::open(full).map_err(|e| e.to_string())?;
            let mut buf = String::new();
            std::io::Read::read_to_string(&mut std::io::Read::take(f, 524289), &mut buf)
                .map_err(|_| "Binary file")?;
            if buf.len() > 524288 {
                return Err("New file exceeds 512 KiB".into());
            }
            buf.lines()
                .map(|l| format!("+{l}"))
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            let bytes = git(
                &cwd,
                &[
                    "--literal-pathspecs",
                    "diff",
                    "--no-ext-diff",
                    "--no-textconv",
                    "HEAD",
                    "--",
                    name,
                ],
            )
            .await?;
            String::from_utf8_lossy(&bytes).into_owned()
        };
        return Ok(ChatEvent::OutputCard {
            name: "Diff".into(),
            content: data,
            language: Some("diff".into()),
            path: Some(name.into()),
        });
    }
    let bytes = git(
        &cwd,
        &[
            "status",
            "--porcelain=v1",
            "--no-renames",
            "-z",
            "--untracked-files=all",
            "--",
            ".",
        ],
    )
    .await?;
    let prefix = git(&cwd, &["rev-parse", "--show-prefix"]).await?;
    let prefix = std::str::from_utf8(&prefix)
        .map_err(|_| "Unsupported Git prefix")?
        .trim_end();
    let options = bytes
        .split(|b| *b == 0)
        .filter_map(|b| {
            let s = std::str::from_utf8(b).ok()?;
            let name = s.get(3..)?.strip_prefix(prefix)?;
            if name.chars().any(char::is_control)
                || exoflow_sdk::tools::workspace_path(&cwd, Path::new(name)).is_err()
            {
                return None;
            }
            Some(format!("{}{name}", s.get(..3)?))
        })
        .take(500)
        .collect();
    Ok(ChatEvent::Changes(options))
}
impl App {
    pub(super) fn diff(&mut self, selected: Option<String>) {
        let cwd = self.cwd.clone();
        let tx = self.events_tx.clone();
        tokio::spawn(async move {
            let event = inspect(cwd.clone(), selected)
                .await
                .unwrap_or_else(ChatEvent::Info);
            let _ = tx.send(event);
        });
    }
    pub(super) fn changes(&mut self, options: Vec<String>) {
        if options.is_empty() {
            self.push_info("No visible workspace changes.".into());
            return;
        }
        self.open_picker(
            PickerKind::Changes,
            "Changes · Enter to inspect",
            options,
            false,
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn changed_and_new_files() {
        let dir = std::env::temp_dir().join(super::super::session::create_id());
        std::fs::create_dir(&dir).unwrap();
        git(&dir, &["init", "-q"]).await.unwrap();
        std::fs::write(dir.join("file.txt"), "old\n").unwrap();
        git(&dir, &["add", "file.txt"]).await.unwrap();
        git(
            &dir,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "--no-gpg-sign",
                "-qm",
                "base",
            ],
        )
        .await
        .unwrap();
        std::fs::write(dir.join("file.txt"), "new\n").unwrap();
        std::fs::write(dir.join("new file.rs"), "fn f() {}").unwrap();
        std::fs::write(dir.join(".env"), "sample").unwrap();
        let ChatEvent::Changes(opts) = inspect(dir.clone(), None).await.unwrap() else {
            panic!()
        };
        assert_eq!(opts, [" M file.txt", "?? new file.rs"]);
        let ChatEvent::OutputCard { content, .. } =
            inspect(dir.clone(), Some(opts[0].clone())).await.unwrap()
        else {
            panic!()
        };
        assert_eq!(crate::ui::diff::stats(&content), (1, 1));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
