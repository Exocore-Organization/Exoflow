//! Opt-in, size-bounded diagnostic logging for terminal status messages.

use std::{
    env,
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

fn log_path() -> Option<PathBuf> {
    (env::var("EXOCODE_LOG_STDOUT").ok().as_deref() == Some("1"))
        .then(|| exoflow_sdk::config::config_dir().join("logs/exoflow.log"))
}

pub fn log_line(category: &str, message: &str) {
    let Some(path) = log_path() else { return };
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let _guard = LOCK.get_or_init(|| Mutex::new(())).lock().ok();
    let clean = format!("{} bytes", message.len());
    if path.is_symlink() || path.parent().is_some_and(|d| d.is_symlink()) {
        return;
    }
    if clean.is_empty() || clean.contains("spinner") || clean.contains("cursor frame") {
        return;
    }
    let Ok(metadata) = fs::metadata(&path) else {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        append(&path, category, &clean);
        return;
    };
    if metadata.len() >= MAX_LOG_BYTES {
        let rotated = path.with_extension("log.1");
        let _ = fs::remove_file(&rotated);
        let _ = fs::rename(&path, rotated);
    }
    append(&path, category, &clean);
}

fn append(path: &PathBuf, category: &str, message: &str) {
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    if let Ok(mut file) = options.open(path) {
        let line = message.lines().collect::<Vec<_>>().join(" ");
        let _ = writeln!(
            file,
            "[{category}] {}",
            line.chars().take(4096).collect::<String>()
        );
    }
}

pub fn strip_terminal_sequences(text: &str) -> String {
    let mut output = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\u{1b}' {
            if !ch.is_control() || ch == '\n' || ch == '\t' {
                output.push(ch);
            }
            continue;
        }
        match chars.next() {
            Some(']') => {
                while let Some(next) = chars.next() {
                    if next == '\u{7}' {
                        break;
                    }
                    if next == '\u{1b}' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            Some('[') => {
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            Some(_) | None => {}
        }
    }
    output.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strips_ansi_and_osc_sequences() {
        assert_eq!(
            strip_terminal_sequences("\x1b[31merror\x1b[0m\x1b]0;title\x07"),
            "error"
        );
    }
}
