//! Bounded parser for ExoFlow's XML and legacy text tool protocols.
//!
//! Native provider tool calls remain preferred. This module handles models that
//! return the same actions as text, while keeping control tags out of the UI.

use serde_json::{Map, Value};

pub(crate) fn table_title(line: &str) -> Option<&str> {
    let attr = line
        .trim()
        .strip_prefix("<box-table-exocore")?
        .strip_suffix('>')?
        .trim();
    if attr.is_empty() {
        return Some("");
    }
    let title = attr.strip_prefix("title=")?;
    let quote = title.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    Some(title.strip_prefix(quote)?.strip_suffix(quote)?.trim())
}

// Presentation-only markup cannot issue legacy tool calls, load files or
// create output cards. Ignore an unfinished block through end of input.
fn outside_tables(raw: &str) -> std::borrow::Cow<'_, str> {
    if !raw.contains("<box-table-exocore") {
        return raw.into();
    }
    let mut table = false;
    let mut text = String::with_capacity(raw.len());
    for line in raw.split_inclusive('\n') {
        if table {
            table = line.trim() != "</box-table-exocore>";
        } else if table_title(line).is_some() {
            table = true;
            text.push('\n');
        } else {
            text.push_str(line);
        }
    }
    text.into()
}

const TOOL_TAGS: &[&str] = &[
    "shell",
    "bash",
    "read",
    "read_file",
    "create",
    "write",
    "write_file",
    "edit_file",
    "search",
    "grep",
    "glob",
    "tree",
    "fetch_site",
    "wikipedia",
    "ask_question",
    "memory",
    "memory_boost",
    "exec",
    "continue",
];
const CONTROL_TAGS: &[&str] = &[
    "tool_call",
    "shell",
    "bash",
    "read",
    "read_file",
    "create",
    "write",
    "write_file",
    "edit_file",
    "search",
    "grep",
    "glob",
    "tree",
    "fetch_site",
    "wikipedia",
    "memory",
    "memory_boost",
    "load",
    "code",
    "diff",
    "exec",
    "rollback",
    "validate",
    "analysis",
    "planning",
    "thinking",
    "think",
    "thought",
    "message",
    "summary",
    "msg",
    "status",
    "modified-message",
    "ask_question",
    "done",
    "continue",
];

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedToolCall {
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputKind {
    Code,
    Diff,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedOutputBlock {
    pub kind: OutputKind,
    pub content: String,
    pub language: Option<String>,
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
// Retained for the audited parser API; the terminal avoids a second classification request.
#[allow(dead_code)]
pub struct AnalysisResult {
    pub intent: Option<String>,
    pub rewritten: String,
}

/// Return executable tool calls embedded in provider text.
/// Fenced code is ignored; explicit ```text blocks are treated as protocol text.
pub fn parse_tool_calls(raw: &str) -> Vec<ParsedToolCall> {
    let outside = outside_tables(raw);
    let raw = outside.as_ref();
    let text = unwrap_text_blocks(raw);
    let mut calls = Vec::new();
    let mut seen = Vec::new();

    for name in TOOL_TAGS {
        let open = format!("<{name}");
        let lower = text.to_ascii_lowercase();
        let mut cursor = 0;
        while let Some(relative) = lower[cursor..].find(&open) {
            let start = cursor + relative;
            if in_code_fence(&text, start) {
                cursor = start + open.len();
                continue;
            }
            let Some(end_open) = text[start..].find('>') else {
                break;
            };
            let end_open = start + end_open;
            let attrs = parse_attrs(&text[start + open.len()..end_open]);
            let self_closing = text[start..=end_open].trim_end().ends_with("/>");
            let (end, body) = if self_closing {
                (end_open + 1, String::new())
            } else {
                let close = format!("</{name}>");
                let Some(relative_end) = lower[end_open + 1..].find(&close) else {
                    cursor = end_open + 1;
                    continue;
                };
                let end_body = end_open + 1 + relative_end;
                (
                    end_body + close.len(),
                    text[end_open + 1..end_body].trim().to_owned(),
                )
            };
            if let Some(call) = invocation(name, attrs, body)
                && !seen.contains(&(call.name.clone(), call.arguments.to_string()))
            {
                seen.push((call.name.clone(), call.arguments.to_string()));
                calls.push(call);
            }
            cursor = end.max(end_open + 1);
        }
    }

    parse_wrapped_json_calls(&text, &mut calls, &mut seen);
    parse_bracket_calls(&text, &mut calls, &mut seen);
    calls
}

/// Extract immediate code and diff cards from the source's non-tool output tags.
pub fn parse_output_blocks(raw: &str) -> Vec<ParsedOutputBlock> {
    let outside = outside_tables(raw);
    let raw = outside.as_ref();
    let text = unwrap_text_blocks(raw);
    let lower = text.to_ascii_lowercase();
    let mut cursor = 0;
    let mut outputs = Vec::new();
    while cursor < text.len() {
        let next = ["<code", "<diff"]
            .iter()
            .filter_map(|marker| {
                lower[cursor..]
                    .find(marker)
                    .map(|offset| (cursor + offset, *marker))
            })
            .min_by_key(|(offset, _)| *offset);
        let Some((start, marker)) = next else { break };
        let Some(open_end_rel) = text[start..].find('>') else {
            break;
        };
        let open_end = start + open_end_rel + 1;
        let tag = if marker == "<code" { "code" } else { "diff" };
        let boundary = text.as_bytes().get(start + marker.len()).copied();
        if boundary.is_some_and(|byte| !byte.is_ascii_whitespace() && byte != b'>' && byte != b'/')
        {
            cursor = start + marker.len();
            continue;
        }
        if in_code_fence(&text, start) {
            cursor = open_end;
            continue;
        }
        let close = format!("</{tag}>");
        let Some(close_rel) = lower[open_end..].find(&close) else {
            break;
        };
        let end = open_end + close_rel;
        let content = text[open_end..end].trim();
        if !content.is_empty() {
            let attrs = parse_attrs(&text[start + marker.len()..open_end - 1]);
            let language = attrs.get("lang").and_then(Value::as_str).map(str::to_owned);
            let path = ["path", "file", "title"]
                .iter()
                .find_map(|key| attrs.get(*key).and_then(Value::as_str))
                .map(str::to_owned);
            let kind = if tag == "code" {
                OutputKind::Code
            } else {
                OutputKind::Diff
            };
            if !outputs
                .iter()
                .any(|output: &ParsedOutputBlock| output.kind == kind && output.content == content)
            {
                outputs.push(ParsedOutputBlock {
                    kind,
                    content: content.to_owned(),
                    language,
                    path,
                });
            }
        }
        cursor = end + close.len();
    }
    outputs
}

/// Parse the source's legacy `[Tool Call: name] {...}` and `<TOOL_CALL: name>` forms.
fn parse_wrapped_json_calls(
    text: &str,
    calls: &mut Vec<ParsedToolCall>,
    seen: &mut Vec<(String, String)>,
) {
    let lower = text.to_ascii_lowercase();
    let markers = ["tool_call:", "tool call:"];
    let mut cursor = 0;
    loop {
        let next = markers
            .iter()
            .filter_map(|marker| {
                lower[cursor..]
                    .find(marker)
                    .map(|offset| (cursor + offset, *marker))
            })
            .min_by_key(|(offset, _)| *offset);
        let Some((start, marker)) = next else { break };
        if in_code_fence(text, start) {
            cursor = start + marker.len();
            continue;
        }
        let mut index = start + marker.len();
        while index < text.len() && text.as_bytes()[index].is_ascii_whitespace() {
            index += 1;
        }
        let name_start = index;
        while index < text.len()
            && (text.as_bytes()[index].is_ascii_alphanumeric()
                || matches!(text.as_bytes()[index], b'_' | b'-'))
        {
            index += 1;
        }
        let name = text[name_start..index].to_ascii_lowercase();
        if !TOOL_TAGS.contains(&name.as_str()) {
            cursor = (index + 1).min(text.len());
            continue;
        }
        while index < text.len() && text.as_bytes()[index].is_ascii_whitespace() {
            index += 1;
        }
        if index < text.len() && matches!(text.as_bytes()[index], b']' | b'>') {
            index += 1;
        }
        while index < text.len() && text.as_bytes()[index].is_ascii_whitespace() {
            index += 1;
        }
        let Some(end) = json_object_end(text, index) else {
            cursor = index.max(start + marker.len());
            continue;
        };
        if let Ok(args) = serde_json::from_str::<Value>(&text[index..end])
            && let Some(object) = args.as_object()
            && let Some(call) = invocation(&name, object.clone(), String::new())
        {
            let key = (call.name.clone(), call.arguments.to_string());
            if !seen.contains(&key) {
                seen.push(key);
                calls.push(call);
            }
        }
        cursor = end;
        while cursor < text.len() && text.as_bytes()[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        for closer in ["[/tool_call]", "</tool_call>"] {
            if lower[cursor..].starts_with(closer) {
                cursor += closer.len();
                break;
            }
        }
    }
}

fn json_object_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.get(start) != Some(&b'{') {
        return None;
    }
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, byte) in bytes.iter().copied().enumerate().skip(start) {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' => depth += 1,
            b'}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(offset + 1);
                }
            }
            _ => {}
        }
    }
    None
}

// Retained for parity with the source export; the interactive terminal routes directly.
#[allow(dead_code)]
pub fn parse_analysis(text: &str) -> AnalysisResult {
    let analysis = extract_tag(text, "analysis");
    let Some(parsed) = analysis.and_then(|body| serde_json::from_str::<Value>(&body).ok()) else {
        return AnalysisResult {
            intent: None,
            rewritten: String::new(),
        };
    };
    let intent = parsed
        .get("intent")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let rewritten = parsed
        .get("rewritten")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_owned();
    if !matches!(intent.as_str(), "greeting" | "explain" | "code") {
        return AnalysisResult {
            intent: None,
            rewritten: String::new(),
        };
    }
    let intent = Some(intent);
    AnalysisResult { intent, rewritten }
}

// Retained for the audited CLI enhancement flow, which is not part of this terminal path.
#[allow(dead_code)]
pub fn extract_modified_message(text: &str) -> Option<String> {
    extract_tag(text, "modified-message")
        .or_else(|| extract_delimited(text, "!modified-message!", "!modified-message!"))
}

fn extract_tag(text: &str, tag: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = lower.find(&open)? + open.len();
    let end = lower[start..].find(&close).map(|offset| start + offset)?;
    Some(text[start..end].trim().to_owned())
}

fn extract_delimited(text: &str, open: &str, close: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let start = lower.find(open)? + open.len();
    let end = lower[start..].find(close).map(|offset| start + offset)?;
    Some(text[start..end].trim().to_owned())
}

fn invocation(name: &str, attrs: Map<String, Value>, body: String) -> Option<ParsedToolCall> {
    let mut args = Value::Object(attrs);
    if let Ok(parsed) = serde_json::from_str::<Value>(&body)
        && parsed.is_object()
    {
        args = parsed;
    }
    let object = args.as_object_mut()?;
    let attr = |key: &str| object.get(key).and_then(Value::as_str).map(str::to_owned);
    match name {
        "shell" | "bash" => {
            if !body.is_empty() {
                object.insert("command".into(), Value::String(body));
            }
            if !object.contains_key("command")
                && let Some(command) = object.get("commandLine").cloned()
            {
                object.insert("command".into(), command);
            }
        }
        "exec" => {
            if !object.get("command").is_some_and(Value::is_string) {
                return None;
            }
            object.remove("description");
            object.remove("rollback");
        }
        "continue" => {}
        "read" | "read_file" => {
            let path = attr("path")
                .or_else(|| attr("filePath"))
                .or_else(|| attr("file_path"))
                .or_else(|| (!body.is_empty()).then_some(body.clone()));
            if let Some(path) = path {
                object.insert("filePath".into(), Value::String(path));
            }
        }
        "create" | "write" | "write_file" | "edit_file" => {
            let path = attr("path")
                .or_else(|| attr("filePath"))
                .or_else(|| attr("file_path"));
            if let Some(path) = path {
                object.insert("filePath".into(), Value::String(path));
            }
            if !body.is_empty() && serde_json::from_str::<Value>(&body).is_err() {
                object.insert("content".into(), Value::String(body));
            }
        }
        "search" => {
            if !object.contains_key("query")
                && let Some(pattern) = object.get("pattern").cloned()
            {
                object.insert("query".into(), pattern);
            }
            if !object.contains_key("query") && !body.is_empty() {
                object.insert("query".into(), Value::String(body.clone()));
            }
        }
        "grep" | "glob" | "tree" | "fetch_site" | "wikipedia" | "ask_question" | "memory"
        | "memory_boost" => {
            if name == "memory_boost" && !object.contains_key("content") && !body.is_empty() {
                object.insert("content".into(), Value::String(body.clone()));
            }
            let key = match name {
                "grep" | "glob" => Some("pattern"),
                "tree" => Some("path"),
                "fetch_site" => Some("url"),
                "wikipedia" => Some("query"),
                "ask_question" => Some("question"),
                _ => None,
            };
            if let Some(key) = key
                && !object.contains_key(key)
                && !body.is_empty()
            {
                object.insert(key.to_owned(), Value::String(body.clone()));
            }
        }
        _ => return None,
    }
    let normalized_name = match name {
        "bash" => "shell",
        "exec" => "shell",
        "read_file" => "read",
        "write_file" | "edit_file" => "write",
        "memory_boost" => "memory",
        other => other,
    };
    for key in ["offset", "limit", "depth", "timeout"] {
        if let Some(Value::String(value)) = object.get(key).cloned()
            && let Ok(number) = value.parse::<u64>()
        {
            object.insert(key.to_owned(), Value::Number(number.into()));
        }
    }
    Some(ParsedToolCall {
        name: normalized_name.to_owned(),
        arguments: args,
    })
}

fn parse_bracket_calls(
    text: &str,
    calls: &mut Vec<ParsedToolCall>,
    seen: &mut Vec<(String, String)>,
) {
    let lower = text.to_ascii_lowercase();
    let mut cursor = 0;
    while let Some(relative) = lower[cursor..].find("[tool_call:") {
        let start = cursor + relative;
        let Some(header_end_rel) = text[start..].find(']') else {
            break;
        };
        let header_end = start + header_end_rel;
        let name = text[start + 11..header_end].trim().to_ascii_lowercase();
        let body_start = header_end + 1;
        let Some(end_rel) = lower[body_start..].find("[/tool_call]") else {
            break;
        };
        let end = body_start + end_rel;
        if TOOL_TAGS.contains(&name.as_str())
            && let Ok(args) = serde_json::from_str::<Value>(text[body_start..end].trim())
            && let Some(call) = invocation(
                &name,
                args.as_object().cloned().unwrap_or_default(),
                String::new(),
            )
        {
            let key = (call.name.clone(), call.arguments.to_string());
            if !seen.contains(&key) {
                seen.push(key);
                calls.push(call);
            }
        }
        cursor = end + "[/tool_call]".len();
    }
}

fn parse_attrs(source: &str) -> Map<String, Value> {
    let bytes = source.as_bytes();
    let mut result = Map::new();
    let mut index = 0;
    while index < bytes.len() {
        while index < bytes.len() && (bytes[index].is_ascii_whitespace() || bytes[index] == b'/') {
            index += 1;
        }
        let key_start = index;
        while index < bytes.len()
            && (bytes[index].is_ascii_alphanumeric()
                || bytes[index] == b'_'
                || bytes[index] == b'-')
        {
            index += 1;
        }
        if index == key_start {
            index += 1;
            continue;
        }
        let key = &source[key_start..index];
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() || bytes[index] != b'=' {
            continue;
        }
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() || !matches!(bytes[index], b'\'' | b'"') {
            continue;
        }
        let quote = bytes[index];
        index += 1;
        let value_start = index;
        while index < bytes.len() && bytes[index] != quote {
            index += 1;
        }
        let value = decode_entities(&source[value_start..index]);
        result.insert(key.to_owned(), Value::String(value));
        index = (index + 1).min(bytes.len());
    }
    result
}

fn decode_entities(text: &str) -> String {
    text.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Extract user-facing text, with a plain-text fallback when no message tag exists.
pub fn extract_messages(raw: &str) -> String {
    let text = unwrap_text_blocks(raw);
    let mut parts = Vec::new();
    for tag in ["message", "summary", "msg"] {
        let lower = text.to_ascii_lowercase();
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let mut cursor = 0;
        while let Some(relative) = lower[cursor..].find(&open) {
            let start = cursor + relative + open.len();
            let end = lower[start..]
                .find(&close)
                .map(|i| start + i)
                .unwrap_or(text.len());
            let content = text[start..end].trim();
            if !content.is_empty() {
                parts.push(strip_control_tags(content));
            }
            cursor = if end == text.len() {
                end
            } else {
                end + close.len()
            };
            if cursor >= text.len() {
                break;
            }
        }
    }
    if !parts.is_empty() {
        return parts.join("\n");
    }
    let lower = text.to_ascii_lowercase();
    for tag in ["message", "summary", "msg"] {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        if let Some(start) = lower.rfind(&open) {
            let body_start = start + open.len();
            if !lower[body_start..].contains(&close) {
                let content = text[body_start..].trim();
                if !content.is_empty() {
                    return strip_control_tags(content);
                }
            }
        }
    }
    strip_control_tags(raw)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedTag {
    Load {
        path: String,
    },
    Summary {
        content: String,
    },
    Planning {
        content: String,
    },
    Status {
        status_type: Option<String>,
        content: String,
    },
    Validate {
        content: String,
    },
    Rollback {
        content: String,
    },
    Done {
        content: String,
    },
    Thinking {
        content: String,
    },
    Message {
        content: String,
    },
    TeamOutput {
        team: String,
        content: String,
    },
    AskQuestion {
        question: String,
    },
    Continue {
        content: String,
    },
    Analysis {
        content: String,
    },
    Msg {
        content: String,
    },
    ModifiedMessage {
        content: String,
    },
}

impl ParsedTag {
    #[allow(dead_code)]
    pub fn tag_name(&self) -> &'static str {
        match self {
            ParsedTag::Load { .. } => "load",
            ParsedTag::Summary { .. } => "summary",
            ParsedTag::Planning { .. } => "planning",
            ParsedTag::Status { .. } => "status",
            ParsedTag::Validate { .. } => "validate",
            ParsedTag::Rollback { .. } => "rollback",
            ParsedTag::Done { .. } => "done",
            ParsedTag::Thinking { .. } => "thinking",
            ParsedTag::Message { .. } => "message",
            ParsedTag::TeamOutput { .. } => "team-output",
            ParsedTag::AskQuestion { .. } => "ask_question",
            ParsedTag::Continue { .. } => "continue",
            ParsedTag::Analysis { .. } => "analysis",
            ParsedTag::Msg { .. } => "msg",
            ParsedTag::ModifiedMessage { .. } => "modified-message",
        }
    }
}

#[allow(dead_code)]
fn extract_tag_content(text: &str, tag: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = lower.find(&open)? + open.len();
    let end = lower[start..].find(&close).map(|offset| start + offset)?;
    Some(text[start..end].trim().to_owned())
}

fn extract_attr_value(text: &str, attr: &str) -> Option<String> {
    let pattern = format!("{attr}=\"");
    let lower = text.to_ascii_lowercase();
    let start = lower.find(&pattern)? + pattern.len();
    let end = text[start..].find('"').map(|offset| start + offset)?;
    Some(text[start..end].to_owned())
}

/// Parse all control tags from the model output, returning a sequence of ParsedTag.
/// This mirrors the TypeScript parse_tags logic from tags.tsx.
/// Parses both raw text and unwrapped ```text``` blocks to catch tags in both.
pub fn parse_tags(raw: &str) -> Vec<ParsedTag> {
    let outside = outside_tables(raw);
    let raw = outside.as_ref();
    let unwrapped = unwrap_text_blocks(raw);
    let mut all_tags = Vec::new();
    let mut seen = std::collections::HashSet::new();

    // Parse from both raw and unwrapped text to catch tags in ```text``` blocks
    for text in [raw, &unwrapped] {
        if raw == unwrapped && text.as_ptr() != raw.as_ptr() {
            continue;
        }
        let lower = text.to_ascii_lowercase();

        // Define tag configurations: (canonical_name, [aliases])
        let tag_configs: &[(&str, &[&str])] = &[
            ("load", &["load"]),
            ("summary", &["summary"]),
            ("planning", &["planning"]),
            ("status", &["status"]),
            ("validate", &["validate"]),
            ("rollback", &["rollback"]),
            ("done", &["done"]),
            ("thinking", &["thinking", "think", "thought"]),
            ("message", &["message"]),
            ("team-output", &["team-output"]),
            ("ask_question", &["ask_question"]),
            ("continue", &["continue"]),
            ("analysis", &["analysis"]),
            ("msg", &["msg"]),
            ("modified-message", &["modified-message"]),
        ];

        for (canonical, aliases) in tag_configs {
            for alias in *aliases {
                let open = format!("<{alias}");
                let close = format!("</{alias}>");
                let mut cursor = 0;
                while let Some(relative) = lower[cursor..].find(&open) {
                    let start = cursor + relative;
                    if in_code_fence(text, start) {
                        cursor = start + open.len();
                        continue;
                    }
                    let Some(open_end_rel) = text[start..].find('>') else {
                        break;
                    };
                    let open_end = start + open_end_rel + 1;
                    let is_self_closing = text[start..open_end].trim_end().ends_with("/>");
                    let (end, body) = if is_self_closing {
                        (open_end, String::new())
                    } else {
                        let Some(close_rel) = lower[open_end..].find(&close) else {
                            cursor = open_end;
                            continue;
                        };
                        let end_body = open_end + close_rel;
                        (
                            end_body + close.len(),
                            text[open_end..end_body].trim().to_owned(),
                        )
                    };

                    let body_ref = body.clone();
                    let tag = match *canonical {
                        "load" => extract_attr_value(&text[start..open_end], "path")
                            .or_else(|| (!body_ref.is_empty()).then_some(body_ref.clone()))
                            .map(|path| ParsedTag::Load { path }),
                        "summary" => Some(ParsedTag::Summary {
                            content: body_ref.clone(),
                        }),
                        "planning" => Some(ParsedTag::Planning {
                            content: body_ref.clone(),
                        }),
                        "status" => {
                            let status_type = extract_attr_value(&text[start..open_end], "type");
                            Some(ParsedTag::Status {
                                status_type,
                                content: body_ref.clone(),
                            })
                        }
                        "validate" => Some(ParsedTag::Validate {
                            content: body_ref.clone(),
                        }),
                        "rollback" => Some(ParsedTag::Rollback {
                            content: body_ref.clone(),
                        }),
                        "done" => Some(ParsedTag::Done {
                            content: body_ref.clone(),
                        }),
                        "thinking" => Some(ParsedTag::Thinking {
                            content: body_ref.clone(),
                        }),
                        "message" => Some(ParsedTag::Message {
                            content: body_ref.clone(),
                        }),
                        "team-output" => {
                            let team = extract_attr_value(&text[start..open_end], "team")
                                .unwrap_or_default();
                            Some(ParsedTag::TeamOutput {
                                team,
                                content: body_ref.clone(),
                            })
                        }
                        "ask_question" => Some(ParsedTag::AskQuestion {
                            question: body_ref.clone(),
                        }),
                        "continue" => Some(ParsedTag::Continue {
                            content: body_ref.clone(),
                        }),
                        "analysis" => Some(ParsedTag::Analysis {
                            content: body_ref.clone(),
                        }),
                        "msg" => Some(ParsedTag::Msg {
                            content: body_ref.clone(),
                        }),
                        "modified-message" => Some(ParsedTag::ModifiedMessage {
                            content: body_ref.clone(),
                        }),
                        _ => None,
                    };

                    if let Some(tag) = tag {
                        let team_attr =
                            extract_attr_value(&text[start..open_end], "team").unwrap_or_default();
                        let path_attr =
                            extract_attr_value(&text[start..open_end], "path").unwrap_or_default();
                        let key = (
                            tag.tag_name().to_string(),
                            body_ref.clone(),
                            team_attr,
                            path_attr,
                        );
                        if seen.insert(key) {
                            all_tags.push(tag);
                        }
                    }
                    cursor = end;
                }
            }
        }
    }
    all_tags
}

/// Remove control protocol and unfinished control tags while preserving ordinary prose.
pub fn strip_control_tags(raw: &str) -> String {
    let mut text = unwrap_text_blocks(raw).replace('\r', "");
    text.retain(|character| character == '\n' || character == '\t' || !character.is_control());
    text = strip_wrapped_tool_syntax(&text);
    for tag in CONTROL_TAGS {
        let open = format!("<{tag}");
        let mut cursor = 0;
        loop {
            let lower = text.to_ascii_lowercase();
            let Some(relative) = lower[cursor..].find(&open) else {
                break;
            };
            let start = cursor + relative;
            let Some(open_end_rel) = text[start..].find('>') else {
                text.truncate(start);
                break;
            };
            let open_end = start + open_end_rel + 1;
            let is_self_closing = text[start..open_end].trim_end().ends_with("/>");
            if is_self_closing {
                text.replace_range(start..open_end, "");
                cursor = start;
                continue;
            }
            let close = format!("</{tag}>");
            let lower = text.to_ascii_lowercase();
            if let Some(close_rel) = lower[open_end..].find(&close) {
                let end = open_end + close_rel + close.len();
                text.replace_range(start..end, "");
                cursor = start;
            } else {
                text.truncate(start);
                break;
            }
        }
    }
    for (open, close) in [
        ("&shell&", "&/shell&"),
        ("!thinking!", "!thinking!"),
        ("!planning!", "!planning!"),
        ("!message!", "!message!"),
    ] {
        text = strip_delimited_blocks(&text, open, close);
    }
    text.trim().to_owned()
}

fn strip_wrapped_tool_syntax(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut output = String::with_capacity(text.len());
    let mut cursor = 0;
    while cursor < text.len() {
        let next = ["tool_call:", "tool call:"]
            .iter()
            .filter_map(|marker| {
                lower[cursor..]
                    .find(marker)
                    .map(|offset| (cursor + offset, *marker))
            })
            .min_by_key(|(offset, _)| *offset);
        let Some((start, marker)) = next else {
            output.push_str(&text[cursor..]);
            break;
        };
        let syntax_start = start
            .checked_sub(1)
            .filter(|previous| matches!(text.as_bytes()[*previous], b'[' | b'<'))
            .unwrap_or(start);
        output.push_str(&text[cursor..syntax_start]);
        let mut index = start + marker.len();
        while index < text.len()
            && (text.as_bytes()[index].is_ascii_whitespace()
                || text.as_bytes()[index].is_ascii_alphanumeric()
                || matches!(text.as_bytes()[index], b'_' | b'-'))
        {
            index += 1;
        }
        while index < text.len()
            && (text.as_bytes()[index].is_ascii_whitespace()
                || matches!(text.as_bytes()[index], b']' | b'>'))
        {
            index += 1;
        }
        if let Some(end) = json_object_end(text, index) {
            let mut suffix = end;
            while suffix < text.len() && text.as_bytes()[suffix].is_ascii_whitespace() {
                suffix += 1;
            }
            let mut consumed_closer = false;
            for closer in ["[/tool_call]", "</tool_call>"] {
                if lower[suffix..].starts_with(closer) {
                    cursor = suffix + closer.len();
                    consumed_closer = true;
                    break;
                }
            }
            if !consumed_closer {
                cursor = end;
            }
        } else {
            output.push_str(&text[start..index]);
            cursor = index.max(start + marker.len());
        }
    }
    output
}

fn strip_delimited_blocks(text: &str, open: &str, close: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut output = String::with_capacity(text.len());
    let mut cursor = 0;
    while let Some(relative) = lower[cursor..].find(open) {
        let start = cursor + relative;
        output.push_str(&text[cursor..start]);
        let body_start = start + open.len();
        if let Some(close_offset) = lower[body_start..].find(close) {
            cursor = body_start + close_offset + close.len();
        } else {
            cursor = text.len();
            break;
        }
    }
    output.push_str(&text[cursor..]);
    output
}

fn unwrap_text_blocks(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("```text") {
        result.push_str(&rest[..start]);
        let body_start = start + "```text".len();
        let after = &rest[body_start..];
        if let Some(end) = after.find("```") {
            result.push_str(&after[..end]);
            rest = &after[end + 3..];
        } else {
            result.push_str(after);
            rest = "";
        }
    }
    result.push_str(rest);
    result
}

fn in_code_fence(text: &str, index: usize) -> bool {
    let before = &text[..index.min(text.len())];
    let fences = before.matches("```").count();
    if fences.is_multiple_of(2) {
        return false;
    }
    before.rfind("```").is_some_and(|fence| {
        let language = before[fence + 3..].lines().next().unwrap_or("").trim();
        !language.eq_ignore_ascii_case("text")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_plain_and_tagged_messages_without_control_markup() {
        assert_eq!(
            extract_messages("Hello, project looks good."),
            "Hello, project looks good."
        );
        assert_eq!(
            extract_messages("<thinking>private</thinking><message>Done.</message>"),
            "Done."
        );
        assert_eq!(
            extract_messages("Before <shell>pwd</shell> after"),
            "Before  after"
        );
    }

    #[test]
    fn parses_and_normalizes_xml_tool_calls() {
        let calls = parse_tool_calls(
            "<message>Checking</message><read path=\"src/main.rs\" offset=\"2\" limit=\"5\" />",
        );
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "read");
        assert_eq!(calls[0].arguments["filePath"], "src/main.rs");
        assert_eq!(calls[0].arguments["offset"], 2);
    }

    #[test]
    fn ignores_tools_inside_code_and_deduplicates_repeated_tags() {
        let calls = parse_tool_calls(
            "```rust\n<shell>bad</shell>\n```\n<shell>pwd</shell><shell>pwd</shell>",
        );
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].arguments["command"], "pwd");
    }

    #[test]
    fn reads_json_legacy_calls() {
        let calls = parse_tool_calls("[TOOL_CALL: bash]{\"commandLine\":\"pwd\"}[/TOOL_CALL]");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "shell");
        assert_eq!(calls[0].arguments["command"], "pwd");
    }

    #[test]
    fn parses_legacy_tool_call_wrappers_and_hides_them_from_display() {
        let calls = parse_tool_calls(
            "[Tool Call: read] {\"filePath\":\"src/main.rs\",\"offset\":2}\n<TOOL_CALL: tree>{\"path\":\".\",\"depth\":2}</TOOL_CALL>",
        );
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].name, "read");
        assert_eq!(calls[0].arguments["offset"], 2);
        assert_eq!(calls[1].name, "tree");
        assert_eq!(calls[1].arguments["depth"], 2);
        assert_eq!(
            extract_messages("Before [Tool Call: read] {\"path\":\"src/main.rs\"} after"),
            "Before  after"
        );
    }

    #[test]
    fn maps_root_cli_exec_tags_to_permission_gated_shell_calls() {
        let calls = parse_tool_calls(
            "<exec>{\"command\":\"cargo check\",\"timeout\":\"4500\",\"description\":\"Check Rust\",\"rollback\":\"git restore .\"}</exec>",
        );
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "shell");
        assert_eq!(calls[0].arguments["command"], "cargo check");
        assert_eq!(calls[0].arguments["timeout"], 4500);
        assert!(calls[0].arguments.get("description").is_none());
        assert!(calls[0].arguments.get("rollback").is_none());
        assert!(parse_tool_calls("<exec>not-json</exec>").is_empty());
    }

    #[test]
    fn parses_continue_as_a_bounded_control_call() {
        let calls = parse_tool_calls("<continue>take the next action</continue>");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "continue");
        assert!(calls[0].arguments.as_object().unwrap().is_empty());
        assert!(extract_messages("<continue>next</continue>").is_empty());
    }

    #[test]
    fn extracts_analysis_modified_message_and_unclosed_display_blocks() {
        assert_eq!(
            parse_analysis("<analysis>{\"intent\":\"CODE\",\"rewritten\":\"fix it\"}</analysis>"),
            AnalysisResult {
                intent: Some("code".into()),
                rewritten: "fix it".into()
            }
        );
        assert_eq!(
            parse_analysis(
                "<analysis>{\"intent\":\"unknown\",\"rewritten\":\"ignore\"}</analysis>"
            ),
            AnalysisResult {
                intent: None,
                rewritten: String::new()
            }
        );
        assert_eq!(
            extract_modified_message("!MODIFIED-MESSAGE!rewritten request!MODIFIED-MESSAGE!"),
            Some("rewritten request".into())
        );
        assert_eq!(
            extract_messages("<message>Still streaming"),
            "Still streaming"
        );
    }

    #[test]
    fn extracts_source_code_and_diff_cards_but_ignores_fenced_examples() {
        let blocks = parse_output_blocks(
            "<code lang=\"rust\" path=\"src/lib.rs\">fn ready() {}</code><diff path=\"src/lib.rs\">@@ -1 +1 @@\n-old\n+new</diff>\n```xml\n<code lang=\"rust\">example</code>\n```",
        );
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].kind, OutputKind::Code);
        assert_eq!(blocks[0].language.as_deref(), Some("rust"));
        assert_eq!(blocks[0].path.as_deref(), Some("src/lib.rs"));
        assert_eq!(blocks[0].content, "fn ready() {}");
        assert_eq!(blocks[1].kind, OutputKind::Diff);
        assert_eq!(blocks[1].path.as_deref(), Some("src/lib.rs"));
        assert!(blocks[1].content.contains("+new"));
    }

    #[test]
    fn parses_control_tags_into_parsed_tag_variants() {
        let text = "<load path=\"README.md\"/><summary>Done</summary><planning>Step 1</planning><status>Working</status><validate>OK</validate><rollback>Revert</rollback><done>Finished</done><thinking>Internal</thinking><message>Hello</message><team-output team=\"1\">Output</team-output><ask_question>Choose?</ask_question><continue>Next</continue>";
        let tags = parse_tags(text);
        assert_eq!(tags.len(), 12);
        assert!(matches!(tags[0], ParsedTag::Load { ref path } if path == "README.md"));
        assert!(matches!(tags[1], ParsedTag::Summary { ref content } if content == "Done"));
        assert!(matches!(tags[2], ParsedTag::Planning { ref content } if content == "Step 1"));
        assert!(matches!(tags[3], ParsedTag::Status { ref content, .. } if content == "Working"));
        assert!(matches!(tags[4], ParsedTag::Validate { ref content } if content == "OK"));
        assert!(matches!(tags[5], ParsedTag::Rollback { ref content } if content == "Revert"));
        assert!(matches!(tags[6], ParsedTag::Done { ref content } if content == "Finished"));
        assert!(matches!(tags[7], ParsedTag::Thinking { ref content } if content == "Internal"));
        assert!(matches!(tags[8], ParsedTag::Message { ref content } if content == "Hello"));
        assert!(
            matches!(tags[9], ParsedTag::TeamOutput { ref team, ref content } if team == "1" && content == "Output")
        );
        assert!(
            matches!(tags[10], ParsedTag::AskQuestion { ref question } if question == "Choose?")
        );
        assert!(matches!(tags[11], ParsedTag::Continue { ref content } if content == "Next"));
    }

    #[test]
    fn ignores_tags_inside_code_fences() {
        let text = "```rust\n<load path=\"ignored\"/>\n```\n<load path=\"real.md\"/>";
        let tags = parse_tags(text);
        assert_eq!(tags.len(), 1);
        assert!(matches!(tags[0], ParsedTag::Load { ref path } if path == "real.md"));
    }

    #[test]
    fn load_tag_falls_back_to_body_when_no_path_attr() {
        let tags = parse_tags("<load>src/main.rs</load>");
        assert_eq!(tags.len(), 1);
        assert!(matches!(tags[0], ParsedTag::Load { ref path } if path == "src/main.rs"));
    }

    #[test]
    fn team_output_requires_numeric_team_id() {
        let tags = parse_tags(
            "<team-output team=\"1\">Content</team-output><team-output team=\"abc\">Content</team-output>",
        );
        assert_eq!(tags.len(), 2);
        assert!(matches!(tags[0], ParsedTag::TeamOutput { ref team, .. } if team == "1"));
        assert!(matches!(tags[1], ParsedTag::TeamOutput { ref team, .. } if team == "abc"));
    }

    #[test]
    fn thinking_aliases_map_to_thinking_variant() {
        let tags = parse_tags("<think>One</think><thought>Two</thought><thinking>Three</thinking>");
        assert_eq!(tags.len(), 3);
        let contents: Vec<_> = tags
            .iter()
            .filter_map(|t| match t {
                ParsedTag::Thinking { content } => Some(content.as_str()),
                _ => None,
            })
            .collect();
        assert!(contents.contains(&"One"));
        assert!(contents.contains(&"Two"));
        assert!(contents.contains(&"Three"));
    }

    #[test]
    fn status_tag_extracts_type_attribute() {
        let tags = parse_tags("<status type=\"teammate\">Waiting</status><status>Working</status>");
        assert_eq!(tags.len(), 2);
        assert!(
            matches!(tags[0], ParsedTag::Status { status_type: Some(ref kind), ref content } if kind == "teammate" && content == "Waiting")
        );
        assert!(
            matches!(tags[1], ParsedTag::Status { status_type: None, ref content } if content == "Working")
        );
    }

    #[test]
    fn parses_analysis_msg_and_modified_message_tags() {
        let tags = parse_tags(
            "<analysis>Plan</analysis><msg>Short</msg><modified-message>Rewritten</modified-message>",
        );
        assert_eq!(tags.len(), 3);
        assert!(matches!(tags[0], ParsedTag::Analysis { ref content } if content == "Plan"));
        assert!(matches!(tags[1], ParsedTag::Msg { ref content } if content == "Short"));
        assert!(
            matches!(tags[2], ParsedTag::ModifiedMessage { ref content } if content == "Rewritten")
        );
        assert_eq!(tags[0].tag_name(), "analysis");
        assert_eq!(tags[1].tag_name(), "msg");
        assert_eq!(tags[2].tag_name(), "modified-message");
    }

    #[test]
    fn deduplicates_tags_between_raw_and_unwrapped_text() {
        let text = "```text\n<summary>Once</summary>\n```\n<summary>Once</summary>";
        let tags = parse_tags(text);
        assert_eq!(tags.len(), 1);
        assert!(matches!(tags[0], ParsedTag::Summary { ref content } if content == "Once"));
    }

    #[test]
    fn tags_inside_text_fences_are_parsed() {
        let text = "```text\n<thinking>Hidden plan</thinking>\n```";
        let tags = parse_tags(text);
        assert_eq!(tags.len(), 1);
        assert!(matches!(tags[0], ParsedTag::Thinking { ref content } if content == "Hidden plan"));
    }
    #[test]
    fn display_tables_do_not_dispatch_embedded_controls() {
        let sample = "<box-table-exocore>\nExample | Meaning\n<shell>pwd</shell> | <load path=\"src/lib.rs\"/>\n<diff>a</diff> | output";
        for src in [sample.to_owned(), format!("{sample}\n</box-table-exocore>")] {
            assert!(parse_tool_calls(&src).is_empty());
            assert!(parse_tags(&src).is_empty());
            assert!(parse_output_blocks(&src).is_empty());
        }
        assert_eq!(
            parse_tool_calls(&format!(
                "{sample}\n</box-table-exocore>\n<shell>pwd</shell>"
            ))
            .len(),
            1
        );
    }
}
