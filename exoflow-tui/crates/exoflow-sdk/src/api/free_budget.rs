//! The text gateway accepts a single message, including the tool catalog.
//! Its character limit is independent of token windows and HTTP byte limits.
//! Build a temporary view only. Never mutate stored turns or shorten a user
//! instruction or a transcript submitted for checkpointing.
use crate::error::{Result, SdkError};
use serde_json::Value;

pub const DEEPSEEK_MESSAGE_LIMIT: usize = 20_000;

pub(super) struct Message {
    pub text: String,
    pub reduced: bool,
}

// Counting UTF-16 units also stays within servers counting Unicode scalars.
// Count the decoded field, not its JSON escaping or the HTTP envelope.
pub(super) fn units(value: &str) -> usize {
    value.encode_utf16().count()
}

type Part<'a> = (&'a Value, String);

fn preview(value: &str, cap: usize) -> String {
    const CUT: &str = "\n[… shortened …]\n";
    if units(value) <= cap {
        return value.to_owned();
    }
    if cap < units(CUT) {
        return "…".chars().take(cap).collect();
    }
    let available = cap - units(CUT);
    let mut left = available.div_ceil(2);
    let mut right = available / 2;
    let head = value
        .char_indices()
        .find(|(_, c)| {
            if left < c.len_utf16() {
                return true;
            }
            left -= c.len_utf16();
            false
        })
        .map_or(value.len(), |(i, _)| i);
    let tail = value
        .char_indices()
        .rev()
        .find(|(_, c)| {
            if right < c.len_utf16() {
                return true;
            }
            right -= c.len_utf16();
            false
        })
        .map_or(0, |(i, c)| i + c.len_utf8());
    format!("{}{CUT}{}", &value[..head], &value[tail..])
}

// Keep executable identifiers and parameter keys. Dispatch still validates
// against the full original schemas, including plugin constraints.
fn signatures(tools: &[Value], selection: &str, concise: bool) -> String {
    if tools.is_empty() {
        return String::new();
    }
    let mut lines = format!(
        "\n\n## ACTIVE EXOFLOW TOOL SCHEMAS\n{selection}\nUse exact names. ? marks optional arguments."
    );
    write_signatures(&mut lines, tools, concise);
    lines
}

pub(super) fn write_signatures(lines: &mut String, tools: &[Value], concise: bool) {
    for tool in tools {
        let f = &tool["function"];
        let Some(name) = f["name"].as_str() else {
            continue;
        };
        if concise && name.starts_with("mcp_") {
            lines.push_str(&format!("\n- {name}"));
            continue;
        }
        let schema = &f["parameters"];
        let args = schema["properties"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(key, def)| {
                let required = schema["required"]
                    .as_array()
                    .is_some_and(|list| list.iter().any(|k| k == key));
                let mark = if required { "" } else { "?" };
                format!("{key}{mark}:{}", def["type"].as_str().unwrap_or("value"))
            })
            .collect::<Vec<_>>()
            .join(", ");
        lines.push_str(&format!("\n- {name}({args})"));
        if crate::tools::local_name(name) == "cshell" {
            lines.push_str(
                " — action=start needs command, list takes no other arguments, output and stop need a positive managed job id.",
            );
        }
    }
}

fn size(parts: &[Part<'_>]) -> usize {
    parts.iter().map(|(_, text)| units(text) + 2).sum()
}

fn append(out: &mut String, parts: &[Part<'_>]) {
    for (_, text) in parts {
        out.push_str("\n\n");
        out.push_str(text);
    }
}

// When the newest action alone is large, retain its identity and a labelled
// preview of each result, including errors at the end of a long log. Do not
// emit sliced JSON that might be mistaken for executable tool arguments.
fn latest_exchange(parts: &[Part<'_>], cap: usize) -> Result<String> {
    let mut out = String::new();
    for (index, (msg, text)) in parts.iter().enumerate() {
        let slots = parts.len() - index;
        let available = cap.saturating_sub(units(&out)) / slots;
        if available < 48 {
            return Err(SdkError::new(
                "DeepSeek - Free cannot fit this tool batch in 20,000 characters. Request fewer actions at once.",
            ));
        }
        let room = available - 2;
        out.push_str("\n\n");
        if units(text) <= room {
            out.push_str(text);
        } else if let Some(calls) = msg["tool_calls"].as_array().filter(|v| !v.is_empty()) {
            let names = calls
                .iter()
                .filter_map(|c| c["function"]["name"].as_str())
                .map(crate::tools::wire_name)
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&preview(
                &format!("Assistant actions (arguments omitted): {names}"),
                room,
            ));
        } else {
            out.push_str(&preview(text, room));
        }
    }
    Ok(out)
}

pub(super) fn fit(
    system: &str,
    parts: &[Part<'_>],
    tools: &[Value],
    selection: &str,
    controller: &str,
    limit: usize,
) -> Result<Message> {
    // Allow the entire field for a single plain --print query without labels.
    if let [(m, _)] = parts
        && system.is_empty()
        && tools.is_empty()
        && m["role"] == "user"
    {
        let text = super::message_text(&m["content"]);
        if units(&text) <= limit {
            return Ok(Message {
                text,
                reduced: false,
            });
        }
    }
    // A user message directly after tool results can be a queued instruction
    // within the same active task. Reserve every such instruction, including
    // the original objective, before making any room for tool previews.
    let current = parts
        .iter()
        .enumerate()
        .rposition(|(i, (m, _))| {
            m["role"] == "user" && (i == 0 || parts[i - 1].0["role"] != "tool")
        })
        .unwrap_or(0);
    let (older, turn) = parts.split_at(current);
    let instructions = turn
        .iter()
        .filter(|(m, _)| m["role"] == "user")
        .map(|(_, text)| units(text) + 2)
        .sum::<usize>();
    let notice = "System:\n[Condensed context. Older exchanges or long outputs may be omitted. Verify missing details before acting.]\n";
    let fixed = units(notice) + units(system) + units(controller) + instructions;
    let reserved = (size(turn) - instructions).min(2048);
    let mut catalog = signatures(tools, selection, false);
    if fixed + reserved + units(&catalog) > limit || units(&catalog) > limit / 3 {
        catalog = signatures(tools, selection, true);
    }
    if fixed + reserved + units(&catalog) > limit {
        return Err(SdkError::new(
            "DeepSeek - Free has a 20,000-character message limit including instructions and tools. Shorten the current prompt or reduce attached context and enabled plugins. Local history kept.",
        ));
    }
    // System instructions (permissions, mode, objective) and the current
    // user request must survive intact, even when a tool result is large.
    let mut text = notice.to_owned();
    text.push_str(system);
    text.push_str(&catalog);
    let mut left = limit - units(&text) - instructions - units(controller);
    // Work backwards by exchange. A tool result is never selected without
    // the preceding assistant call. Older user turns are retained whole.
    let mut start = turn.len();
    let mut newest = true;
    let mut recent = String::new();
    while start > 0 {
        if turn[start - 1].0["role"] == "user" {
            start -= 1;
            continue;
        }
        let mut first = start - 1;
        while first > 0 && turn[first].0["role"] == "tool" && turn[first - 1].0["role"] != "user" {
            first -= 1;
        }
        let batch = &turn[first..start];
        let cost = size(batch);
        if cost > left {
            if newest {
                recent = latest_exchange(batch, left)?;
                left -= units(&recent);
            }
            break;
        }
        left -= cost;
        newest = false;
        start = first;
    }
    let mut prior = older.len();
    let mut recap = String::new();
    while prior > 0 {
        let first = older[..prior]
            .iter()
            .rposition(|(m, _)| m["role"] == "user")
            .unwrap_or(0);
        let cost = size(&older[first..prior]);
        if cost > left {
            // An entire previous turn may be dominated by large file reads.
            // Keep the question and final answer together for follow-ups,
            // leaving out all intermediate calls and results as one group.
            let (user, question) = &older[first];
            let (assistant, answer) = &older[prior - 1];
            if prior == older.len()
                && left >= 512
                && user["role"] == "user"
                && assistant["role"] == "assistant"
                && !assistant["tool_calls"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty())
            {
                let gap = "\n\n[Previous exchange condensed]\n\n";
                let room = left - units(gap) - 2;
                let q = preview(question, room / 2);
                let a = preview(answer, room - units(&q));
                recap = format!("\n\n{q}{gap}{a}");
            }
            break;
        }
        left -= cost;
        prior = first;
    }
    text.push_str(&recap);
    append(&mut text, &older[prior..]);
    // Only tool batches can be omitted. Retain the original position of
    // each user instruction relative to all remaining actions and results.
    for part in &turn[..start] {
        if part.0["role"] == "user" {
            append(&mut text, std::slice::from_ref(part));
        }
    }
    text.push_str(&recent);
    append(&mut text, &turn[start..]);
    text.push_str(controller);
    if units(&text) > limit {
        return Err(SdkError::new(
            "DeepSeek - Free request is too large. Session preserved. Use a shorter prompt.",
        ));
    }
    Ok(Message {
        text,
        reduced: true,
    })
}
