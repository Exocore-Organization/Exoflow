//! Chat-only notes are delivered to the owner for review, not written to disk
//! by a model tool. An explicit workspace destination keeps normal tool access.
pub(super) fn notes(prompt: &str) -> bool {
    let lower = prompt.to_lowercase();
    let words: Vec<_> = lower
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();
    let has = |options: &[&str]| words.iter().any(|w| options.contains(w));
    if !has(&["notes", "note", "notebook", "reviewer", "notebooks"])
        || has(&[
            "delete",
            "remove",
            "rename",
            "release",
            "edit",
            "modify",
            "update",
            "commit",
            "deploy",
            "file",
            "files",
            "directory",
            "folder",
            "memory",
            "workspace",
            "markdown",
            "readme",
            "path",
            "plugin",
            "mcp",
            "git",
            "repository",
            "implement",
            "build",
            "fix",
            "app",
            "database",
        ])
        || lower.contains(".md")
        || lower.contains(".txt")
        || lower.contains(".pdf")
        || lower.contains('/')
        || lower.contains('\\')
    {
        return false;
    }
    has(&["notes", "reviewer", "notebook", "notebooks"])
        || has(&[
            "make", "take", "write", "create", "generate", "prepare", "gawan", "gawa", "pagawa",
            "gumawa", "paggawa", "paki", "pakigawa", "save",
        ])
}

pub(super) const INSTRUCTIONS: &str = include_str!("native_cards.txt");

#[test]
fn notebook_and_file_intent_are_distinct() {
    for s in [
        "pwede pagawa ng notes sa Express API",
        "Study notes about graphs",
        "Gawan mo ako ng reviewer sa math",
        "make a note about closures",
    ] {
        assert!(notes(s), "{s}");
    }
    for s in [
        "Implement a notebook app",
        "write notes.md",
        "make release notes",
        "save notes in the workspace",
        "take note of the file path",
        "update notes",
        "notes/intro",
        "note that this is important",
    ] {
        assert!(!notes(s), "{s}");
    }
}
