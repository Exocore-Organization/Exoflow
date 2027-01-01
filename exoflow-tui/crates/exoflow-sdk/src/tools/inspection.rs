//! Local folder inspection for a direct user request. The client supplies an
//! authorized base directory. A model response cannot invoke this fast path.
use super::{ToolContext, workspace_path};
use crate::error::{Result, SdkError};
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use std::{
    fmt::Write,
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio_util::sync::CancellationToken;

const MAX_ENTRIES: usize = 4096;
const MAX_FILES: usize = 128;
const MAX_FILE: usize = 256 * 1024;
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_DEPTH: usize = 16;

#[derive(Default)]
pub struct FolderRead {
    files: Vec<(String, String)>,
    bytes: usize,
    skipped: usize,
    limited: bool,
}

impl FolderRead {
    pub fn count(&self) -> usize {
        self.files.len()
    }

    pub fn summary(&self) -> String {
        let mut s = format!(
            "Read {} text file{} locally · {} bytes · {} skipped entries",
            self.files.len(),
            if self.files.len() == 1 { "" } else { "s" },
            self.bytes,
            self.skipped
        );
        if self.limited {
            s.push_str(" · partial scan (safety limit reached)");
        }
        s
    }

    pub fn inventory(&self) -> String {
        let mut s = self.summary();
        for (name, data) in &self.files {
            let _ = write!(s, "\n{name} · {} bytes", data.len());
        }
        s
    }

    /// Distribute the available byte budget across the files so an oversized
    /// README cannot displace every other file. Only excerpts go to the model.
    pub fn excerpts(&self, cap: usize) -> String {
        self.excerpts_with_coverage(cap).0
    }

    /// The flag is true only when the scan hit no limit and every locally
    /// read file fits in the request, including its label.
    pub fn excerpts_with_coverage(&self, cap: usize) -> (String, bool) {
        let mut complete = !self.limited;
        let mut out = String::new();
        for (index, (name, body)) in self.files.iter().enumerate() {
            let credit = (cap - out.len()) / (self.files.len() - index);
            let label = format!("\n--- {name} ({} bytes) ---\n", body.len());
            if credit < label.len() {
                complete = false;
                continue;
            }
            out.push_str(&label);
            let mut end = (credit - label.len()).min(body.len());
            while !body.is_char_boundary(end) {
                end -= 1;
            }
            complete &= end == body.len();
            out.push_str(&body[..end]);
        }
        (out, complete)
    }
}

pub async fn read_folder(path: &Path, context: &ToolContext) -> Result<FolderRead> {
    let root = context
        .cwd
        .clone()
        .ok_or_else(|| SdkError::new("Missing approved folder"))?;
    let folder = path.to_owned();
    let stop = context.cancellation.child_token();
    let worker = stop.clone();
    let timeout = context.timeout.unwrap_or(Duration::from_secs(15));
    let task = tokio::task::spawn_blocking(move || {
        let path = workspace_path(&root, &folder)?;
        if !path.is_dir() || root.canonicalize()? != root {
            return Err(SdkError::new(
                "Folder is no longer available at the approved path",
            ));
        }
        let mut scan = Scan {
            root: &root,
            folder: &path,
            signal: worker,
            remaining: MAX_ENTRIES,
            read_budget: MAX_BYTES,
            rules: vec![],
            result: FolderRead::default(),
        };
        for ancestor in path
            .ancestors()
            .skip(1)
            .take_while(|p| p.starts_with(&root))
        {
            scan.add_rules(ancestor)?;
        }
        if scan.ignored(&path, true) {
            return Err(SdkError::new("Requested folder is ignored"));
        }
        scan.visit(&path, 0)?;
        Ok(scan.result)
    });
    tokio::select! {
        biased;
        _ = stop.cancelled() => Err(SdkError::new("Folder read cancelled")),
        result = task => result.map_err(|_| SdkError::new("Folder reader stopped"))?,
        _ = tokio::time::sleep(timeout) => {
            stop.cancel();
            Err(SdkError::new("Folder read timed out"))
        }
    }
}

struct Scan<'a> {
    root: &'a Path,
    folder: &'a Path,
    signal: CancellationToken,
    remaining: usize,
    read_budget: usize,
    rules: Vec<Gitignore>,
    result: FolderRead,
}
impl Scan<'_> {
    fn check(&self) -> Result<()> {
        if self.signal.is_cancelled() {
            return Err(SdkError::new("Folder read cancelled"));
        }
        Ok(())
    }

    fn add_rules(&mut self, path: &Path) -> Result<()> {
        let file = path.join(".gitignore");
        let metadata = match file.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            other => other?,
        };
        if !metadata.is_file() || metadata.len() > MAX_FILE as u64 {
            return Err(SdkError::new("Unsafe or oversized ignore file"));
        }
        if metadata.len() as usize > self.read_budget {
            return Err(SdkError::new(
                "Ignore file exceeds the remaining folder read budget",
            ));
        }
        self.read_budget -= metadata.len() as usize;
        let mut rules = GitignoreBuilder::new(path);
        if rules.add(&file).is_some() {
            return Err(SdkError::new("Cannot apply folder ignore rules"));
        }
        self.rules.push(
            rules
                .build()
                .map_err(|_| SdkError::new("Invalid ignore rules"))?,
        );
        Ok(())
    }

    fn ignored(&self, path: &Path, dir: bool) -> bool {
        path.strip_prefix(self.root).map_or(true, |p| {
            p.components().any(|c| {
                let name = c.as_os_str().to_string_lossy().to_ascii_lowercase();
                name.starts_with('.')
                    || matches!(
                        name.as_str(),
                        "target"
                            | "dist"
                            | "vendor"
                            | "node_modules"
                            | "build"
                            | "coverage"
                            | "secrets"
                            | "credentials"
                            | "auth.json"
                            | "kubeconfig"
                    )
                    || name.starts_with("secrets.")
                    || name.starts_with("credentials.")
                    || name.ends_with(".p12")
                    || name.ends_with(".pfx")
            })
        }) || self
            .rules
            .iter()
            .any(|r| r.matched_path_or_any_parents(path, dir).is_ignore())
    }

    fn visit(&mut self, dir: &Path, depth: usize) -> Result<()> {
        self.check()?;
        let before = self.rules.len();
        self.add_rules(dir)?;
        let mut entries = Vec::new();
        for entry in fs::read_dir(dir)? {
            self.check()?;
            if self.remaining == 0 {
                self.result.limited = true;
                break;
            }
            self.remaining -= 1;
            match entry {
                Ok(e) => entries.push(e.path()),
                Err(_) => self.result.skipped += 1,
            }
        }
        entries.sort();
        for item in entries {
            self.check()?;
            if self.result.count() >= MAX_FILES || self.read_budget == 0 {
                self.result.limited = true;
                break;
            }
            let visited = self.inspect(item, depth);
            if !matches!(visited, Ok(true)) {
                self.result.skipped += 1;
            }
        }
        self.rules.truncate(before);
        self.check()
    }

    fn inspect(&mut self, item: PathBuf, depth: usize) -> Result<bool> {
        let name = item.strip_prefix(self.folder).ok().and_then(Path::to_str);
        let Some(name) = name.filter(|s| s.len() <= 512 && !s.chars().any(char::is_control)) else {
            return Ok(false);
        };
        let meta = item.symlink_metadata()?;
        #[cfg(unix)]
        if meta.is_file() {
            use std::os::unix::fs::MetadataExt;
            if meta.nlink() > 1 {
                return Ok(false);
            }
        }
        if (!meta.is_file() && !meta.is_dir()) || self.ignored(&item, meta.is_dir()) {
            return Ok(false);
        }
        let checked = workspace_path(self.root, &item)?;
        if checked != item {
            return Ok(false);
        }
        if meta.is_dir() {
            if depth >= MAX_DEPTH || self.remaining == 0 {
                self.result.limited = true;
                return Ok(false);
            }
            self.visit(&item, depth + 1)?;
            return Ok(true);
        }
        let allowed = self.read_budget.min(MAX_FILE);
        if meta.len() > allowed as u64 {
            self.result.limited = true;
            return Ok(false);
        }
        let mut buf = Vec::new();
        fs::File::open(checked)?
            .take(allowed as u64 + 1)
            .read_to_end(&mut buf)?;
        self.read_budget = self.read_budget.saturating_sub(buf.len());
        if buf.len() > allowed || buf.contains(&0) {
            return Ok(false);
        }
        let Ok(text) = String::from_utf8(buf) else {
            return Ok(false);
        };
        self.result.bytes += text.len();
        self.result.files.push((name.to_owned(), text));
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn explicit_folder_reads_obey_scope_limits_and_cancellation() {
        let root = std::env::temp_dir().join(format!("exoflow-read-{}", std::process::id()));
        let folder = root.join("src");
        fs::create_dir_all(folder.join("nested")).unwrap();
        let root = root.canonicalize().unwrap();
        fs::write(root.join(".gitignore"), "*.secret\n").unwrap();
        for (file, content) in [
            ("a.txt", "visible"),
            ("nested/b.md", "🌱green"),
            ("nested/key.secret", "ignored"),
            ("nested/credentials.json", "private"),
            ("nested/credentials.key", "private"),
            ("nested/.gitignore", "*.out"),
            ("nested/ignored.out", "junk"),
            (".env", "key"),
            ("blob", "binary\0"),
        ] {
            fs::write(folder.join(file), content).unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(folder.join(".env"), folder.join("other")).unwrap();
        let ctx = ToolContext {
            cwd: Some(root.clone()),
            ..Default::default()
        };
        let scan = read_folder(Path::new("src"), &ctx).await.unwrap();
        assert_eq!(scan.count(), 2);
        assert!(scan.inventory().contains("b.md"));
        assert!(!scan.inventory().contains("credentials"));
        let (evidence, complete) = scan.excerpts_with_coverage(2048);
        assert!(complete);
        assert!(!scan.excerpts_with_coverage(1).1);
        assert!(evidence.contains("visible") && evidence.contains("🌱green"));
        for limit in 0..100 {
            assert!(scan.excerpts(limit).len() <= limit);
        }
        assert!(read_folder(Path::new("../"), &ctx).await.is_err());
        assert!(read_folder(&root.join("src/../"), &ctx).await.is_err());
        fs::write(folder.join("huge"), vec![b'a'; MAX_FILE + 1]).unwrap();
        let scan = read_folder(&folder, &ctx).await.unwrap();
        assert!(scan.summary().contains("partial"));
        assert!(!scan.excerpts_with_coverage(2048).1);
        ctx.cancellation.cancel();
        assert!(read_folder(&folder, &ctx).await.is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
