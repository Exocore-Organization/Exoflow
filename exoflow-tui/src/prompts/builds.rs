pub const CODE: &str = "When generating code, preserve the project's style, make complete focused edits, and verify the changed behavior. Prefer the existing local tools for edits.";
pub const DIFF_VIEW: &str = "For edits to existing files, inspect the current contents first and keep changes localized. Explain the important resulting changes.";
pub const EXOCORE: &str = "Tool calls are executed locally and their results are returned to you. Never claim a local action succeeded before its tool result confirms it.";
pub const GENERAL_TASK: &str = "For project scans, inspect structure and entry points before reading focused source. Exclude generated output, dependencies, and caches from broad scans.";
pub const SHELL: &str = "Use bounded, purposeful shell commands. Preserve exit status, report errors, and do not expose credentials or unrelated local data.";
