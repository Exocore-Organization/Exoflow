mod base;
mod files;
mod inspection;
pub use inspection::{FolderRead, read_folder};
mod jobs;
pub use jobs::JobAction;
mod memory;
mod names;
pub use names::{local_name, wire_name};
mod protocol;
mod search;
mod shell;
pub use protocol::{Status, ToolReport, execute_report, validate, workspace_path};
pub use shell::protect_environment;
mod web;
mod wikipedia;

pub use base::{Tool, ToolContext, ToolDefinition, get_registered_tools, get_tool, register_tool};

use serde_json::{Value, json};
use std::{future::Future, pin::Pin, sync::Arc};

use crate::error::{Result, SdkError};
pub use base::format_panel;
fn tool_text(_title: &str, summary: &str, body: &str) -> String {
    format!(
        "{}\n{}",
        base::sanitize_text(summary),
        base::sanitize_text(body)
    )
}

struct BuiltinTool {
    definition: ToolDefinition,
}

impl Tool for BuiltinTool {
    fn definition(&self) -> ToolDefinition {
        self.definition.clone()
    }

    fn report<'a>(
        &'a self,
        input: Value,
        context: Option<&'a mut ToolContext>,
    ) -> Pin<Box<dyn Future<Output = Result<ToolReport>> + Send + 'a>> {
        Box::pin(async move {
            if self.definition.name == "shell" {
                return shell::run(input, context).await;
            }
            execute_builtin(&self.definition.name, input, context)
                .await
                .map(ToolReport::completed)
        })
    }
    fn execute<'a>(
        &'a self,
        input: Value,
        context: Option<&'a mut ToolContext>,
    ) -> Pin<Box<dyn Future<Output = Result<String>> + Send + 'a>> {
        Box::pin(async move { execute_builtin(&self.definition.name, input, context).await })
    }
}

fn string_schema(description: &str) -> Value {
    json!({"type":"string","description":description})
}
fn bool_schema(description: &str) -> Value {
    json!({"type":"boolean","description":description})
}
fn number_schema(description: &str) -> Value {
    json!({"type":"number","description":description})
}
fn definition(
    name: &str,
    description: &str,
    properties: Value,
    required: &[&str],
) -> Arc<dyn Tool> {
    Arc::new(BuiltinTool {
        definition: ToolDefinition {
            name: name.into(),
            description: description.into(),
            input_schema: json!({"type":"object","properties":properties,"required":required}),
        },
    })
}

/// Packaged Android apps use the compiled-in file tools. Termux builds
/// still have a user-managed shell and keep their existing permission checks.
pub const fn supports_shell() -> bool {
    !cfg!(all(target_os = "android", feature = "android-native"))
}

pub(crate) fn builtin_tools() -> Vec<Arc<dyn Tool>> {
    vec![
        definition(
            "ask_question",
            "Ask one necessary question or a group of related questions. Wait for the returned answers. Do not ask again or seek confirmation for routine actions.",
            crate::questions::properties(),
            &[],
        ),
        definition(
            "create",
            "Create a new file (refuses to overwrite existing)",
            json!({"filePath":string_schema("Absolute path to the new file"),"content":string_schema("Content to write")}),
            &["filePath", "content"],
        ),
        definition(
            "read",
            "Read file contents. For project-wide scans, use mode=\"outline\" first to get imports, exports, functions, classes, types, routes, and headings without dumping full files.",
            json!({"filePath":string_schema("Absolute path to the file"),"mode":{"type":"string","enum":["full","outline"],"description":"Use outline for low-token project scans; full reads exact contents"},"offset":number_schema("Starting line (optional)"),"limit":number_schema("Max lines (optional)")}),
            &["filePath"],
        ),
        definition(
            "write",
            "Write content to a file",
            json!({"filePath":string_schema("Absolute path to the file"),"content":string_schema("Content to write")}),
            &["filePath", "content"],
        ),
        definition(
            "edit",
            "Replace one exact unique text span in an existing workspace file. Fails on missing or ambiguous matches.",
            json!({"filePath":string_schema("Workspace file"),"oldText":string_schema("Exact existing text"),"newText":string_schema("Replacement, possibly empty")}),
            &["filePath", "oldText", "newText"],
        ),
        definition(
            "glob",
            "Find files by glob pattern",
            json!({"pattern":string_schema("Glob pattern (e.g. **/*.js)"),"path":string_schema("Directory to search (optional)"),"exclude":string_schema("Comma-separated dirs to exclude (default: node_modules,.git,.exocode,dist,build,.next,coverage,.cache,.turbo,tmp,temp)"),"includeNodeModules":bool_schema("Include node_modules only when explicitly needed (default: false)"),"limit":number_schema("Max matches (default: 100)")}),
            &["pattern"],
        ),
        definition(
            "grep",
            "Search file contents by regex",
            json!({"pattern":string_schema("Regex pattern to search"),"include":string_schema("File pattern (e.g. *.js)"),"path":string_schema("Directory (optional)"),"exclude":string_schema("Comma-separated dirs to exclude (default: node_modules,.git,.exocode,dist,build,.next,coverage,.cache,.turbo,tmp,temp)"),"includeNodeModules":bool_schema("Include node_modules only when explicitly needed (default: false)"),"limit":number_schema("Max result lines (default: 50)")}),
            &["pattern"],
        ),
        definition(
            "memory",
            "Read or update persistent ExoFlow memory. Use this to preserve goals, constraints, progress, blockers, decisions, critical context, next steps, and relevant files across terminal and desktop sessions.",
            json!({"action":{"type":"string","enum":["read","write","append","list"],"description":"Memory operation"},"scope":{"type":"string","enum":["global","project"],"description":"Global and per-workspace memory are stored separately in the ExoFlow data directory."},"name":string_schema("Global memory file name without extension. Common names: user, project, feedback, reference"),"content":string_schema("Markdown memory content for write/append"),"path":string_schema("Optional legacy path alias exoflow/memory.md. Omit for centralized storage."),"cwd":string_schema("Workspace directory for project memory")}),
            &["action"],
        ),
        #[cfg(not(all(target_os = "android", feature = "android-native")))]
        definition(
            "shell",
            "Run an approved shell command. Use tree-exocore or read-exocore for directory and file inspection. Never bypass a denied operation.",
            json!({"command":string_schema("The shell command to run"),"timeout":number_schema("Timeout in ms (optional)"),"cwd":string_schema("Working directory inside the workspace (optional)")}),
            &["command"],
        ),
        definition(
            "tree",
            "List a directory. Use the user-supplied absolute path for an external folder and wait for permission.",
            json!({"path":string_schema("Directory to tree (default: CWD)"),"depth":number_schema("Max traversal depth (default: 3)"),"exclude":string_schema("Comma-separated dirs to exclude (default: node_modules,.git,.exocode,dist,build,.next,coverage,.cache,.turbo,tmp,temp)"),"includeNodeModules":bool_schema("Include node_modules only when explicitly needed (default: false)"),"limit":number_schema("Max output lines (default: 200)")}),
            &[],
        ),
        definition(
            "fetch_site",
            "Fetch and read the text content of a website or URL (converted to Markdown)",
            json!({"url":string_schema("The URL to fetch")}),
            &["url"],
        ),
        definition(
            "search",
            "Search the web using Brave, Bing, and DuckDuckGo",
            json!({"query":string_schema("The search query")}),
            &["query"],
        ),
        definition(
            "wikipedia",
            "Search Wikipedia for information. Use this when the AI doesn't know something and needs to research.",
            json!({"query":string_schema("The search query or article title to look up on Wikipedia")}),
            &["query"],
        ),
    ]
}

pub fn get_tool_definitions() -> Vec<Value> {
    get_registered_tools()
        .iter()
        .map(|tool| tool.definition().to_api_format())
        .collect()
}

/// Normalize legacy tool names and argument keys emitted by older prompt clients.
pub fn normalize_tool_call(name: &str, mut input: Value) -> (String, Value) {
    let normalized = match local_name(&name.to_ascii_lowercase()) {
        "bash" => "shell",
        "read_file" => "read",
        "edit_file" if input.get("oldText").is_some() => "edit",
        "write_file" | "edit_file" => "write",
        "memory_boost" => "memory",
        other => other,
    }
    .to_owned();
    if let Some(object) = input.as_object_mut() {
        let aliases: &[(&str, &str)] = match normalized.as_str() {
            "read" | "write" | "create" | "edit" => {
                &[("path", "filePath"), ("file_path", "filePath")]
            }
            "shell" => &[("commandLine", "command")],
            _ => &[],
        };
        for (alias, canonical) in aliases {
            if !object.contains_key(*canonical)
                && let Some(value) = object.get(*alias).cloned()
            {
                object.insert((*canonical).to_owned(), value);
            }
        }
    }
    (normalized, input)
}

pub async fn execute_tool_by_name(
    name: &str,
    input: Value,
    context: Option<&mut ToolContext>,
) -> Result<String> {
    let report = execute_report(name, input, context).await?;
    if report.failed() {
        return Err(SdkError::new(format!(
            "{}\n{}",
            report.summary(),
            report.output
        )));
    }
    Ok(report.output)
}

#[allow(non_snake_case)]
pub async fn executeToolByName(
    name: &str,
    input: Value,
    context: Option<&mut ToolContext>,
) -> Result<String> {
    execute_tool_by_name(name, input, context).await
}

#[allow(non_snake_case)]
pub fn getToolDefinitions() -> Vec<Value> {
    get_tool_definitions()
}

async fn execute_builtin(
    name: &str,
    input: Value,
    context: Option<&mut ToolContext>,
) -> Result<String> {
    let result = match name {
        "ask_question" => Err(SdkError::new(
            "ask_question requires caller UI interception; no mock user answer is generated.",
        )),
        "create" => files::create(input, context.as_deref()),
        "read" => files::read(input, context.as_deref()),
        "write" => files::write(input, context.as_deref()),
        "edit" => files::edit(input, context.as_deref()),
        "glob" => search::glob(input, context.as_deref()),
        "grep" => search::grep(input, context.as_deref()).await,
        "memory" => memory::memory(input, context.as_deref()),
        "shell" => {
            let report = shell::run(input, context).await?;
            if report.failed() {
                return Err(SdkError::new(format!(
                    "{}\n{}",
                    report.summary(),
                    report.output
                )));
            }
            Ok(report.output)
        }
        "tree" => search::tree(input, context.as_deref()),
        "fetch_site" => web::fetch_site(input, context.as_deref()).await,
        "search" => web::search(input, context.as_deref()).await,
        "wikipedia" => wikipedia::wikipedia(input, context.as_deref()).await,
        _ => Err(SdkError::new(format!("Tool {name} not found"))),
    };
    match result {
        Ok(output) if output.starts_with("Error:") => Err(SdkError::new(output)),
        Ok(output) => Ok(output),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod alias_tests {
    use super::normalize_tool_call;
    use serde_json::json;

    #[test]
    fn maps_legacy_names_and_field_aliases_without_rewriting_general_path_fields() {
        let (name, input) = normalize_tool_call("read_file", json!({"path":"src/lib.rs"}));
        assert_eq!(name, "read");
        assert_eq!(input["filePath"], "src/lib.rs");
        let (name, input) = normalize_tool_call("bash", json!({"commandLine":"pwd"}));
        assert_eq!(name, "shell");
        assert_eq!(input["command"], "pwd");
        let (name, input) = normalize_tool_call("tree", json!({"path":"src"}));
        assert_eq!(name, "tree");
        assert_eq!(input.get("filePath"), None);
    }
}
