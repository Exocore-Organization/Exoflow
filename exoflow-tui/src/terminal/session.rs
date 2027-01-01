use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use exoflow_sdk::config::{atomic_write, config_dir, legacy_config_dir, valid_storage_path};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_SESSION_BYTES: u64 = 4 * 1024 * 1024;
const MAX_SESSIONS: usize = 100;
const MAX_PROMPT_HISTORY: usize = 1_000;
const MAX_PROMPT_HISTORY_BYTES: usize = 4 * 1024 * 1024;
const MAX_LEGACY_META_BYTES: u64 = 64 * 1024;
const MAX_LEGACY_TURN_FILES: usize = 512;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub schema_version: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) compaction: Option<super::context::Report>,
    #[serde(default)]
    pub tokens: u64,
    #[serde(default)]
    pub tasks: super::tasks::Tasks,
    #[serde(default)]
    pub goal: Option<super::goal::Goal>,
    #[serde(default)]
    pub usage: exoflow_sdk::usage::Usage,
    pub id: String,
    pub title: String,
    pub model: String,
    pub cwd: String,
    pub updated_at: String,
    pub messages: Vec<Value>,
}

pub fn create_id() -> String {
    let micros = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros();
    format!("{micros}-{}", std::process::id())
}

pub fn load(id: &str) -> Option<Session> {
    if !valid_id(id) || removed(id) {
        return None;
    }
    read_recoverable(&session_path(id))
        .filter(|v| v.id == id)
        .or_else(|| legacy_project_session_path(id).and_then(|path| read_recoverable(&path)))
        .or_else(|| {
            legacy_sessions_dirs()
                .into_iter()
                .find_map(|directory| read_recoverable(&directory.join(format!("{id}.json"))))
        })
        .or_else(|| {
            legacy_config_dir()?;
            legacy_session_roots()
                .into_iter()
                .find_map(|directory| read_legacy_session(&directory.join(id), id))
        })
}

fn directories() -> Vec<PathBuf> {
    let mut dirs = vec![sessions_dir()];
    dirs.extend(legacy_sessions_dirs());
    if legacy_config_dir().is_some()
        && let Ok(cwd) = std::env::current_dir()
        && project_session_directory_is_safe(&cwd)
    {
        dirs.push(project_sessions_dir(&cwd));
    }
    let mut visited = std::collections::HashSet::new();
    dirs.retain(|path| visited.insert(path.clone()));
    dirs
}

/// Prefer the active store over old copies. Decode one conversation at a time,
/// so migration and search never hold all transcripts in memory together.
fn visit(dirs: Vec<PathBuf>, mut accept: impl FnMut(Session)) {
    let mut seen = std::collections::HashSet::new();
    let reset = config_dir().join(".reset-v1").exists();
    for dir in dirs {
        if !valid_storage_path(&dir) {
            continue;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let session = if kind.is_dir() && !reset && !path.with_extension("json").exists() {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .and_then(|id| read_legacy_session(&path, id))
            } else if kind.is_file()
                && (path.extension().is_some_and(|ext| ext == "json")
                    || (path.extension().is_some_and(|ext| ext == "bak")
                        && !path.with_extension("json").exists()))
            {
                read_recoverable(&path.with_extension("json"))
            } else {
                None
            };
            if let Some(session) = session
                && seen.insert(session.id.clone())
                && !removed(&session.id)
            {
                accept(session);
            }
        }
    }
}

pub struct Summary {
    pub id: String,
    pub title: String,
    pub updated_at: String,
}

pub fn search(query: &str) -> Vec<Summary> {
    search_dirs(directories(), query)
}
fn search_dirs(dirs: Vec<PathBuf>, query: &str) -> Vec<Summary> {
    let [active, _] = search_lists(dirs, query);
    active
}

pub(super) fn catalogue() -> [Vec<Summary>; 2] {
    search_lists(directories(), "")
}

fn search_lists(dirs: Vec<PathBuf>, query: &str) -> [Vec<Summary>; 2] {
    let query = query.to_lowercase();
    let mut lists = [Vec::new(), Vec::new()];
    visit(dirs, |saved| {
        let recent = &mut lists[usize::from(saved.archived)];
        if query.is_empty()
            || saved.title.to_lowercase().contains(&query)
            || saved.id.to_lowercase().contains(&query)
            || saved
                .messages
                .iter()
                .filter_map(|m| m["content"].as_str())
                .any(|v| v.to_lowercase().contains(&query))
        {
            let item = Summary {
                id: saved.id,
                title: saved.title.chars().take(120).collect(),
                updated_at: saved.updated_at.chars().take(64).collect(),
            };
            let i = recent.partition_point(|s: &Summary| {
                (&s.updated_at, &s.id) > (&item.updated_at, &item.id)
            });
            if i < MAX_SESSIONS {
                recent.insert(i, item);
                recent.truncate(MAX_SESSIONS);
            }
        }
    });
    lists
}

pub fn internal(message: &Value) -> bool {
    message["internal"] == true
        || (message["role"] == "user"
            && matches!(
                message["content"].as_str(),
                Some(
                    "[System: Execution loop advanced. Continue from the current state.]"
                        | "[Plan mode blocked code/diff output. Return an actionable plan without code or patches.]"
                )
            ))
}

/// Recover previous prompts if the dedicated prompt history is missing.
pub fn prompt_sessions() -> Vec<Session> {
    let mut count = 0;
    let mut remaining = MAX_PROMPT_HISTORY_BYTES;
    let mut result = Vec::new();
    for saved in search("") {
        let Some(mut session) = load(&saved.id) else {
            continue;
        };
        session.messages.reverse();
        session.messages.retain(|message| {
            let Some(text) = message["content"].as_str() else {
                return false;
            };
            if message["role"] != "user"
                || internal(message)
                || count == MAX_PROMPT_HISTORY
                || text.len() > remaining
            {
                return false;
            }
            count += 1;
            remaining -= text.len();
            true
        });
        session.messages.reverse();
        if !session.messages.is_empty() {
            result.push(session)
        }
        if count == MAX_PROMPT_HISTORY || remaining == 0 {
            break;
        }
    }
    result
}

pub fn save(session: &Session) -> std::io::Result<()> {
    if !valid_id(&session.id) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "invalid session id",
        ));
    }
    let dest = session_path(&session.id);
    if removed(&session.id) {
        return Err(std::io::Error::other(
            "Conversation deleted in another window.",
        ));
    }
    if let Some(previous) = read_session(&dest) {
        if previous.archived && !session.archived {
            return Err(std::io::Error::other(
                "Restore this archived conversation before saving.",
            ));
        }
        write_session_file(&dest.with_extension("bak"), &previous)?;
    }
    write_session_file(&dest, session)
}

// Deleting a migrated chat must never alter the original project or import
// a second copy of the same conversation on the next launch.
const REMOVED: &[u8] = b"ExoFlow deleted session v1";
fn removed(id: &str) -> bool {
    session_path(id).with_extension("deleted").exists()
}

pub(super) fn check_history_item(id: &str) -> Result<(), String> {
    if !valid_id(id) || removed(id) {
        return Err("Conversation no longer available.".into());
    }
    check_files(&session_path(id), id)
}

fn check_files(path: &Path, id: &str) -> Result<(), String> {
    let mut found = false;
    for ext in ["json", "bak"] {
        let file = path.with_extension(ext);
        match fs::symlink_metadata(&file) {
            Ok(meta) if meta.is_file() && read_session(&file).is_some_and(|s| s.id == id) => {
                found = true;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err("Cannot safely modify this conversation or its recovery copy.".into()),
        }
    }
    if !found {
        return Err("This chat is unavailable in the active session store.".into());
    }
    Ok(())
}

// Caller holds the session's exclusive writer lock. The archive flag lives
// inside the session so the transcript and its visibility change atomically.
pub(super) fn change_history(id: &str, action: &str, title: &str) -> Result<(), String> {
    if !valid_id(id) || removed(id) {
        return Err("Conversation no longer available.".into());
    }
    update_history(&session_path(id), id, action, title)
}

fn update_history(path: &Path, id: &str, action: &str, title: &str) -> Result<(), String> {
    check_files(path, id)?;
    if action == "delete" {
        let backup = path.with_extension("bak");
        if backup.exists() {
            fs::remove_file(backup).map_err(|e| e.to_string())?;
        }
        if path.exists() {
            fs::remove_file(path).map_err(|e| e.to_string())?;
        }
        if load(id).is_some() {
            atomic_write(&path.with_extension("deleted"), REMOVED).map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    let mut saved = read_recoverable(path).ok_or("Conversation no longer available.")?;
    match action {
        "archive" | "restore" => saved.archived = action == "archive",
        "rename" => saved.title = title.to_owned(),
        _ => return Err("Unknown history action.".into()),
    }
    // Preserve the existing recovery copy rather than overwriting it with
    // identical messages when only display metadata changed.
    write_session_file(path, &saved).map_err(|e| e.to_string())
}

pub fn migrate_sessions_to_data_dir() {
    if legacy_config_dir().is_none() || config_dir().join(".sessions-v1").exists() {
        return;
    }
    let mut success = true;
    visit(directories(), |session| {
        let destination = session_path(&session.id);
        if !destination.exists() {
            success &= write_session_file(&destination, &session).is_ok();
        }
    });
    if !data_dir().join("prompt-history.json").exists() {
        let history = load_prompt_history();
        if !history.is_empty() {
            success &= save_prompt_history(&history).is_ok();
        }
    }
    if success {
        let _ = atomic_write(&config_dir().join(".sessions-v1"), b"1");
    }
}

pub fn load_prompt_history() -> Vec<String> {
    let mut paths = vec![data_dir().join("prompt-history.json")];
    paths.extend(
        legacy_data_dirs()
            .into_iter()
            .map(|directory| directory.join("prompt-history.json")),
    );
    if let Some(directory) = legacy_config_dir() {
        paths.push(directory.join("prompt-history.json"));
    }
    for path in paths {
        if let Some(history) =
            read_prompt_history(&path).or_else(|| read_prompt_history(&path.with_extension("bak")))
        {
            return history;
        }
    }
    Vec::new()
}

fn read_prompt_history(path: &Path) -> Option<Vec<String>> {
    if !valid_storage_path(path.parent()?) || !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    if file
        .metadata()
        .ok()
        .is_none_or(|metadata| metadata.len() > MAX_PROMPT_HISTORY_BYTES as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    if file
        .take(MAX_PROMPT_HISTORY_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() > MAX_PROMPT_HISTORY_BYTES
    {
        return None;
    }
    Some(
        serde_json::from_slice::<Vec<String>>(&bytes)
            .ok()?
            .into_iter()
            .filter(|prompt| !prompt.trim().is_empty())
            .rev()
            .take(MAX_PROMPT_HISTORY)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect(),
    )
}

pub fn save_prompt_history(history: &[String]) -> std::io::Result<()> {
    write_prompt_history(&data_dir().join("prompt-history.json"), history)
}

fn write_prompt_history(path: &Path, history: &[String]) -> std::io::Result<()> {
    // Count the actual JSON bytes once, including escaping, commas and brackets.
    // A single oversized prompt must not clear the previously restorable history.
    let mut size = 2usize;
    let mut recent = Vec::new();
    for prompt in history
        .iter()
        .rev()
        .filter(|s| !s.trim().is_empty())
        .take(MAX_PROMPT_HISTORY)
    {
        let bytes = serde_json::to_vec(prompt).map_err(std::io::Error::other)?;
        size = size.saturating_add(bytes.len() + usize::from(!recent.is_empty()));
        if size > MAX_PROMPT_HISTORY_BYTES {
            if recent.is_empty() {
                return Err(std::io::Error::other(
                    "Prompt exceeds the history size limit.",
                ));
            }
            break;
        }
        recent.push(prompt);
    }
    recent.reverse();
    if let Some(previous) = read_prompt_history(path) {
        atomic_write(
            &path.with_extension("bak"),
            &serde_json::to_vec(&previous).map_err(std::io::Error::other)?,
        )?;
    }
    atomic_write(
        path,
        &serde_json::to_vec(&recent).map_err(std::io::Error::other)?,
    )
}

fn write_session_file(destination: &Path, session: &Session) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(session).map_err(std::io::Error::other)?;
    if bytes.len() as u64 > MAX_SESSION_BYTES {
        return Err(std::io::Error::other(
            "Session exceeds 4 MiB. Compact first.",
        ));
    }
    atomic_write(destination, &bytes)
}

fn read_recoverable(path: &Path) -> Option<Session> {
    let id = path.file_stem()?.to_str()?;
    read_session(path)
        .filter(|s| s.id == id)
        .or_else(|| read_session(&path.with_extension("bak")).filter(|s| s.id == id))
}

pub fn snapshot(session: &Session, checkpoint: bool) -> std::io::Result<PathBuf> {
    if !valid_id(&session.id) {
        return Err(std::io::Error::other("invalid session ID"));
    }
    let folder = if checkpoint { "checkpoints" } else { "exports" };
    let id = create_id();
    let path = data_dir().join(folder).join(format!("{id}.json"));
    write_session_file(&path, session)?;
    Ok(path)
}
pub fn checkpoint(id: &str) -> Option<Session> {
    if !valid_id(id) {
        return None;
    }
    let path = data_dir().join("checkpoints").join(format!("{id}.json"));
    let mut session = read_session(&path)?;
    session.id = create_id();
    session.updated_at = now_string();
    Some(session)
}

pub fn expire(days: u64, active: &str) -> std::io::Result<()> {
    if days == 0 {
        return Ok(());
    }
    let dir = sessions_dir();
    if !valid_storage_path(&dir) || !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
        return Ok(());
    }
    for item in fs::read_dir(dir)?.flatten() {
        let path = item.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Some(sess) = read_session(&path) else {
            continue;
        };
        if sess.schema_version != 1 || sess.id == active || session_path(&sess.id) != path {
            continue;
        }
        let Some(age) = item.metadata()?.modified()?.elapsed().ok() else {
            continue;
        };
        if age.as_secs() / 86400 >= days {
            fs::remove_file(&path)?;
            let backup = path.with_extension("bak");
            if read_session(&backup).is_some_and(|s| s.id == sess.id) {
                fs::remove_file(backup)?;
            }
        }
    }
    Ok(())
}

pub fn clear_state(root: &Path) -> std::io::Result<()> {
    if !fs::symlink_metadata(root)?.is_dir() {
        return Err(std::io::Error::other("invalid application directory"));
    }
    atomic_write(&root.join(".reset-v1"), b"1")?;
    for (sub, name) in [
        ("remote", "devices.json"),
        ("migrations", "mobile-ui-v1.json"),
    ] {
        let dir = root.join(sub);
        let file = dir.join(name);
        if valid_storage_path(&dir) && fs::symlink_metadata(&file).is_ok_and(|m| m.is_file()) {
            fs::remove_file(file)?;
        }
    }
    for name in [
        "username.json",
        "settings.json",
        "providers.json",
        "prompt-history.json",
        "prompt-history.bak",
        ".sessions-v1",
    ] {
        let path = root.join(name);
        if fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() || m.is_symlink()) {
            fs::remove_file(path)?;
        }
    }
    let logs = root.join("logs");
    if valid_storage_path(&logs) {
        for filename in ["exoflow.log", "exoflow.log.1"] {
            let path = logs.join(filename);
            if fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
                fs::remove_file(path)?;
            }
        }
    }
    let projects = root.join("projects");
    if fs::symlink_metadata(&projects).is_ok_and(|m| m.is_dir()) {
        for entry in fs::read_dir(&projects)?.flatten() {
            let key = entry.file_name();
            if !entry.file_type()?.is_dir()
                || !key
                    .to_str()
                    .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                continue;
            }
            let path = entry.path().join("memory.md");
            if fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
                fs::remove_file(path)?
            }
            let skills = entry.path().join("skills");
            if fs::symlink_metadata(&skills).is_ok_and(|m| m.is_dir()) {
                for skill in fs::read_dir(skills)?.flatten() {
                    if skill.file_type()?.is_file()
                        && skill.path().extension().is_some_and(|e| e == "md")
                    {
                        fs::remove_file(skill.path())?
                    }
                }
            }
        }
    }
    for name in ["sessions", "checkpoints", "exports", "memory", "artifacts"] {
        let dir = root.join(name);
        if !valid_storage_path(&dir) || !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        for entry in fs::read_dir(&dir)?.flatten() {
            let path = entry.path();
            if !entry.file_type()?.is_file() {
                continue;
            }
            let ext = path.extension().and_then(|v| v.to_str()).unwrap_or("");
            let stem = path.file_stem().and_then(|v| v.to_str()).unwrap_or("");
            let generated = stem.split_once('-').is_some_and(|(l, r)| {
                l.len() >= 12 && l.parse::<u64>().is_ok() && r.parse::<u32>().is_ok()
            });
            if (name == "artifacts"
                && ext == "png"
                && stem.strip_prefix("preview-").is_some_and(|s| {
                    s.split_once('-').is_some_and(|(pid, ts)| {
                        pid.parse::<u32>().is_ok() && ts.parse::<u128>().is_ok()
                    })
                }))
                || (name == "artifacts"
                    && ext == "txt"
                    && stem.strip_prefix("tool-").is_some_and(|s| {
                        s.split_once('-').is_some_and(|(pid, ts)| {
                            pid.parse::<u32>().is_ok() && ts.parse::<u128>().is_ok()
                        })
                    }))
                || (name == "memory"
                    && ext == "md"
                    && (config_dir() == root || data_dir() == root)
                    && (root.ends_with("exocore/exoflow")
                        || root.ends_with("exocore/exoFlow")
                        || root.ends_with("Exocore/ExoFlow")))
                || (name == "sessions"
                    && ext == "deleted"
                    && valid_id(stem)
                    && entry.metadata()?.len() == REMOVED.len() as u64
                    && fs::read(&path).is_ok_and(|bytes| bytes == REMOVED))
                || (matches!(ext, "json" | "bak") && (generated || read_session(&path).is_some()))
            {
                fs::remove_file(path)?;
            }
        }
    }
    Ok(())
}

pub fn now_string() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format!("{secs:020}")
}

pub fn session_from(id: String, model: &str, cwd: &Path, messages: Vec<Value>) -> Session {
    let title = messages
        .iter()
        .find(|message| message.get("role").and_then(Value::as_str) == Some("user"))
        .and_then(|message| message.get("content"))
        .and_then(Value::as_str)
        .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_else(|| "(no message)".into());
    Session {
        schema_version: 1,
        compaction: None,
        archived: false,
        tasks: Default::default(),
        goal: None,
        tokens: 0,
        usage: Default::default(),
        id,
        title: title.chars().take(120).collect(),
        model: model.to_owned(),
        cwd: cwd.to_string_lossy().into_owned(),
        updated_at: now_string(),
        messages,
    }
}

pub fn data_dir() -> PathBuf {
    exoflow_sdk::config::data_dir()
}

fn sessions_dir() -> PathBuf {
    data_dir().join("sessions")
}

fn legacy_sessions_dir() -> PathBuf {
    legacy_config_dir()
        .map(|directory| directory.join("sessions"))
        .unwrap_or_else(|| config_dir().join("sessions"))
}

fn project_sessions_dir(cwd: &Path) -> PathBuf {
    cwd.join(".exocode/conversations")
}

fn legacy_project_session_path(id: &str) -> Option<PathBuf> {
    legacy_config_dir()?;
    std::env::current_dir()
        .ok()
        .filter(|cwd| project_session_directory_is_safe(cwd))
        .map(|cwd| project_sessions_dir(&cwd).join(format!("{id}.json")))
}

fn legacy_data_dirs() -> Vec<PathBuf> {
    exoflow_sdk::config::previous_dirs()
}

fn legacy_sessions_dirs() -> Vec<PathBuf> {
    let mut directories = vec![legacy_sessions_dir()];
    directories.extend(
        legacy_data_dirs()
            .into_iter()
            .map(|directory| directory.join("sessions")),
    );
    directories
}

fn legacy_session_roots() -> Vec<PathBuf> {
    let mut roots = legacy_sessions_dirs();

    roots.sort();
    roots.dedup();
    roots
}

fn project_session_directory_is_safe(cwd: &Path) -> bool {
    [cwd.join(".exocode"), cwd.join(".exocode/conversations")]
        .iter()
        .all(|path| {
            fs::symlink_metadata(path)
                .ok()
                .is_none_or(|metadata| !metadata.file_type().is_symlink())
        })
}

pub(super) fn session_path(id: &str) -> PathBuf {
    sessions_dir().join(format!("{id}.json"))
}

pub(super) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn read_session(path: &Path) -> Option<Session> {
    if !fs::symlink_metadata(path).ok()?.is_file() || !valid_storage_path(path.parent()?) {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_SESSION_BYTES {
        return None;
    }
    let mut contents = Vec::new();
    file.take(MAX_SESSION_BYTES + 1)
        .read_to_end(&mut contents)
        .ok()?;
    if contents.len() as u64 > MAX_SESSION_BYTES {
        return None;
    }
    let session = serde_json::from_slice::<Session>(&contents).ok()?;
    (session.schema_version <= 1 && valid_id(&session.id)).then_some(session)
}

fn read_legacy_session(directory: &Path, id: &str) -> Option<Session> {
    if !valid_id(id) || !valid_storage_path(directory) {
        return None;
    }
    let metadata = fs::symlink_metadata(directory).ok()?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return None;
    }
    let metadata_text = read_regular_text(&directory.join("session.txt"), MAX_LEGACY_META_BYTES)?;
    let metadata = metadata_text
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            Some((key.trim(), value.trim()))
        })
        .collect::<std::collections::HashMap<_, _>>();
    let model = metadata.get("model")?.to_string();
    if model.is_empty() {
        return None;
    }

    let entries = fs::read_dir(directory).ok()?;
    let mut turn_files = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            let sequence = name.strip_prefix("turn-")?.strip_suffix(".txt")?;
            if sequence.is_empty() || !sequence.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            Some((name.to_owned(), entry.path()))
        })
        .collect::<Vec<_>>();
    turn_files.sort_by(|left, right| left.0.cmp(&right.0));
    turn_files.truncate(MAX_LEGACY_TURN_FILES);

    let mut used = metadata_text.len() as u64;
    let mut messages = Vec::new();
    for (_, path) in turn_files {
        let remaining = MAX_SESSION_BYTES.saturating_sub(used);
        if remaining == 0 {
            break;
        }
        let Some(text) = read_regular_text(&path, remaining) else {
            continue;
        };
        used = used.saturating_add(text.len() as u64);
        parse_legacy_turn(&text, &mut messages);
    }
    let cwd = read_regular_text(&directory.join("cd.txt"), 4096)
        .map(|path| path.trim().to_owned())
        .filter(|path| !path.is_empty())
        .or_else(|| {
            std::env::current_dir()
                .ok()
                .map(|path| path.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| ".".into());
    let first_message = messages
        .iter()
        .find(|message| message.get("role").and_then(Value::as_str) == Some("user"))
        .and_then(|message| message.get("content").and_then(Value::as_str))
        .unwrap_or("");
    let title = metadata
        .get("title")
        .map(|value| value.chars().take(120).collect())
        .filter(|value: &String| !value.is_empty())
        .unwrap_or_else(|| {
            first_message
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(120)
                .collect()
        });
    Some(Session {
        schema_version: 1,
        compaction: None,
        archived: false,
        tasks: Default::default(),
        goal: None,
        tokens: 0,
        usage: Default::default(),
        id: id.to_owned(),
        title,
        model,
        cwd,
        updated_at: metadata
            .get("updatedAt")
            .map(|value| value.to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(now_string),
        messages,
    })
}

fn read_regular_text(path: &Path, limit: u64) -> Option<String> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > limit {
        return None;
    }
    let file = fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > limit {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn parse_legacy_turn(raw: &str, messages: &mut Vec<Value>) {
    let mut role = None;
    let mut content = String::new();
    let flush = |role: Option<&str>, content: &mut String, messages: &mut Vec<Value>| {
        if let Some(role) = role {
            let text = content.trim().to_owned();
            if !text.is_empty() {
                messages.push(serde_json::json!({"role":role,"content":text}));
            }
        }
        content.clear();
    };
    for line in raw.split_inclusive('\n') {
        match line.trim_end_matches(['\r', '\n']) {
            "== USER ==" | "== ASSISTANT ==" => {
                flush(role, &mut content, messages);
                role = Some(if line.trim_start().starts_with("== USER") {
                    "user"
                } else {
                    "assistant"
                });
            }
            _ => content.push_str(line),
        }
    }
    flush(role, &mut content, messages);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_timestamped_and_path_safe() {
        let id = create_id();
        assert!(valid_id(&id));
        assert!(!valid_id("../settings"));
        assert!(!valid_id(""));
        assert!(!valid_id(&"x".repeat(81)));
    }

    #[test]
    fn title_uses_first_user_request_and_is_bounded() {
        let messages = vec![
            serde_json::json!({"role":"assistant","content":"Hello"}),
            serde_json::json!({"role":"user","content":"  Help    me fix this"}),
        ];
        let session = session_from("valid-1".into(), "model", Path::new("/workspace"), messages);
        assert_eq!(session.title, "Help me fix this");
        assert_eq!(session.cwd, "/workspace");
    }

    #[test]
    fn reads_bounded_legacy_turn_sessions_without_following_symlinks() {
        let root = std::env::temp_dir().join(format!(
            "exoflow-legacy-session-test-{}-{}",
            std::process::id(),
            create_id()
        ));
        let directory = root.join("abc123");
        fs::create_dir_all(&directory).unwrap();
        fs::write(
            directory.join("session.txt"),
            "model: chatgpt-free\nusername: Test User\nstartedAt: 2026-12-01T00:00:00.000Z\nupdatedAt: 2026-12-02T00:00:00.000Z\ntitle: Legacy chat\n",
        )
        .unwrap();
        fs::write(directory.join("cd.txt"), "/workspace\n").unwrap();
        fs::write(
            directory.join("turn-0001.txt"),
            "== USER ==\n  Inspect this project  \n== ASSISTANT ==\nI will inspect it.\n",
        )
        .unwrap();
        fs::write(directory.join("turn-0002.txt"), "== USER ==\nContinue.\n").unwrap();

        let session = read_legacy_session(&directory, "abc123").unwrap();
        assert_eq!(session.model, "chatgpt-free");
        assert_eq!(session.cwd, "/workspace");
        assert_eq!(session.title, "Legacy chat");
        assert_eq!(session.updated_at, "2026-12-02T00:00:00.000Z");
        assert_eq!(session.messages.len(), 3);
        assert_eq!(session.messages[0]["role"], "user");
        assert_eq!(session.messages[0]["content"], "Inspect this project");
        assert_eq!(session.messages[1]["role"], "assistant");
        assert_eq!(session.messages[2]["content"], "Continue.");

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(&directory, root.join("linked-session")).unwrap();
            assert!(read_legacy_session(&root.join("linked-session"), "linked-session").is_none());
            fs::remove_file(directory.join("turn-0002.txt")).unwrap();
            symlink(
                directory.join("turn-0001.txt"),
                directory.join("turn-0002.txt"),
            )
            .unwrap();
            let session = read_legacy_session(&directory, "abc123").unwrap();
            assert_eq!(session.messages.len(), 2);
        }

        let _ = fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn project_session_paths_reject_symlinked_state_directories() {
        use std::os::unix::fs::symlink;

        let root = std::env::temp_dir().join(format!(
            "exoflow-session-path-test-{}-{}",
            std::process::id(),
            create_id()
        ));
        let external = root.join("external");
        let project = root.join("project");
        fs::create_dir_all(&external).unwrap();
        fs::create_dir_all(&project).unwrap();
        symlink(&external, project.join(".exocode")).unwrap();
        assert!(!project_session_directory_is_safe(&project));
        let _ = fs::remove_dir_all(root);
    }
    #[test]
    fn recovers_prompt_backup_and_protects_oversized_updates() {
        let d = std::env::temp_dir().join(create_id());
        let path = d.join("prompt-history.json");
        write_prompt_history(&path, &["old".into()]).unwrap();
        write_prompt_history(&path, &["new".into()]).unwrap();
        assert!(write_prompt_history(&path, &["\"".repeat(MAX_PROMPT_HISTORY_BYTES / 2)]).is_err());
        assert_eq!(read_prompt_history(&path).unwrap(), ["new"]);
        fs::write(&path, b"{").unwrap();
        assert_eq!(
            read_prompt_history(&path)
                .or_else(|| read_prompt_history(&path.with_extension("bak")))
                .unwrap(),
            ["old"]
        );
        fs::create_dir(d.join("logs")).unwrap();
        fs::write(d.join("logs/exoflow.log"), b"sample").unwrap();
        fs::write(d.join("logs/other.log"), b"keep").unwrap();
        clear_state(&d).unwrap();
        assert!(!path.exists() && !path.with_extension("bak").exists());
        assert!(!d.join("logs/exoflow.log").exists());
        assert!(d.join("logs/other.log").exists());
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn search_filters_before_capping_and_preserves_whole_sessions() {
        let d = std::env::temp_dir().join(create_id());
        fs::create_dir(&d).unwrap();
        for n in 0..=MAX_SESSIONS {
            let id = format!("sess-{n:04}");
            let messages = vec![
                serde_json::json!({"role":"user","content":"sample"}),
                serde_json::json!({"role":"assistant","content":if n==0{"Needle"}else{"ok"}}),
            ];
            let mut session = session_from(id.clone(), "test", &d, messages);
            session.updated_at = format!("{n:020}");
            let ext = if n == 0 { "bak" } else { "json" };
            fs::write(
                d.join(format!("{id}.{ext}")),
                serde_json::to_vec(&session).unwrap(),
            )
            .unwrap();
        }
        assert_eq!(search_dirs(vec![d.clone()], "").len(), MAX_SESSIONS);
        let found = search_dirs(vec![d.clone()], "needle");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "sess-0000");
        let full = read_recoverable(&d.join("sess-0000.json")).unwrap();
        assert_eq!(full.messages.len(), 2);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn history_actions_keep_messages_and_reject_unrelated_backup_files() {
        let root = std::env::temp_dir().join(create_id());
        let id = create_id();
        let file = root.join(format!("{id}.json"));
        let backup = file.with_extension("bak");
        let messages = vec![serde_json::json!({"role":"user","content":"Saved question"})];
        let original = session_from(id.clone(), "model", &root, messages);
        write_session_file(&file, &original).unwrap();
        update_history(&file, &id, "rename", "New title").unwrap();
        update_history(&file, &id, "archive", "").unwrap();
        let [visible, archived] = search_lists(vec![root.clone()], "");
        assert!(visible.is_empty());
        assert_eq!(archived[0].title, "New title");
        update_history(&file, &id, "restore", "").unwrap();
        assert_eq!(search_dirs(vec![root.clone()], "")[0].id, id);
        assert_eq!(read_recoverable(&file).unwrap().messages, original.messages);
        fs::write(&backup, b"unrelated").unwrap();
        assert!(update_history(&file, &id, "delete", "").is_err());
        assert!(file.exists());
        assert_eq!(fs::read(&backup).unwrap(), b"unrelated");
        write_session_file(&backup, &original).unwrap();
        update_history(&file, &id, "delete", "").unwrap();
        assert!(!file.exists() && !backup.exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn corruption_backup_and_reset_scope() {
        let d = std::env::temp_dir().join(create_id());
        let id = create_id();
        let file = d.join("sessions").join(format!("{id}.json"));
        let sess = session_from(id.clone(), "test", &d, vec![]);
        write_session_file(&file.with_extension("bak"), &sess).unwrap();
        fs::write(&file, b"{").unwrap();
        assert_eq!(read_recoverable(&file).unwrap().id, id);
        fs::write(d.join("mine.txt"), b"mine").unwrap();
        fs::write(d.join("sessions/other.json"), b"{}").unwrap();
        clear_state(&d).unwrap();
        assert!(!file.exists() && !file.with_extension("bak").exists());
        assert!(d.join("mine.txt").exists() && d.join("sessions/other.json").exists());
        fs::remove_dir_all(d).unwrap();
    }
}
