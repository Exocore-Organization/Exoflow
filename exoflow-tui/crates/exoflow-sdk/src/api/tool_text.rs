//! Text-only providers can mix an action announcement with the tool envelope.
//! Hold potential protocol bytes until the complete response can be validated.
//! Never mine arbitrary prose, quoted examples or code for executable calls.
use super::{parse_dsml_tool_calls, parse_exocode_tool_calls, parse_json_tool_calls};
use serde_json::Value;
use std::sync::LazyLock;

pub(crate) enum Reply {
    Answer,
    Calls(Vec<Value>),
    Repair,
}

/// Return the length of the safe, immediately displayable part of a delta.
/// The withheld suffix lives in SseState.text, within the normal response limit.
pub(super) fn prose_len(delta: &str) -> usize {
    delta.find(['{', '<', '`', '[']).unwrap_or(delta.len())
}

/// Keep streaming prose while withholding possible JSON until the provider
/// has sent its final event. This adapter never promotes an action from a
/// narrative, a table, a code fence, a transcript, or a single bare object.
#[derive(Default)]
pub(crate) struct Standalone {
    text: String,
    shown: usize,
}

impl Standalone {
    pub fn push<'a>(&mut self, piece: &'a str) -> crate::Result<&'a str> {
        if self.text.len().saturating_add(piece.len()) > super::MAX_API_RESPONSE_BYTES {
            return Err(crate::SdkError::new("Text response exceeds 8 MiB"));
        }
        let n = if self.shown == self.text.len() {
            prose_len(piece)
        } else {
            0
        };
        self.shown += n;
        self.text.push_str(piece);
        Ok(&piece[..n])
    }

    pub fn finish(&self, tools: &[Value]) -> (Reply, &str) {
        let source = self.text.trim();
        let reply = if source.contains("<box-table-exocore") && !source.starts_with('{') {
            Reply::Answer
        } else {
            match classify(source, tools, true) {
                Reply::Calls(calls)
                    if source.strip_prefix('{').is_some_and(|obj| {
                        let key = obj.trim_start();
                        key.starts_with(r#""tools""#) || key.starts_with(r#""tool_calls""#)
                    }) =>
                {
                    Reply::Calls(calls)
                }
                Reply::Calls(_) => Reply::Repair,
                other => other,
            }
        };
        (reply, &self.text[self.shown..])
    }
}

fn inspection(name: &str) -> bool {
    matches!(
        crate::tools::local_name(name),
        "tree" | "glob" | "grep" | "read"
    )
}

// Some text providers echo the historical transcript syntax and invent the
// next tool result. Only replay complete, leading inspection requests. No
// model-authored result enters history or acts as another instruction.
fn historical_inspection(mut text: &str, schemas: &[Value]) -> Reply {
    let mut actions = Vec::new();
    while let Some(rest) = text.strip_prefix("[Tool call:") {
        let Some((name, args)) = rest.split_once(']') else {
            return Reply::Repair;
        };
        let name = name.trim();
        if !inspection(name) || actions.len() >= 32 {
            return Reply::Repair;
        }
        let mut values = serde_json::Deserializer::from_str(args).into_iter::<Value>();
        let Some(Ok(input @ Value::Object(_))) = values.next() else {
            return Reply::Repair;
        };
        actions.push(serde_json::json!({"name":name,"input":input}));
        text = args[values.byte_offset()..].trim_start();
    }
    if !text.is_empty() && !text.starts_with("Tool result:") {
        return Reply::Repair;
    }
    let calls = parse_json_tool_calls(&serde_json::json!({"tools":actions}).to_string(), schemas);
    if calls.is_empty() {
        Reply::Repair
    } else {
        Reply::Calls(calls)
    }
}

pub(super) fn classify(text: &str, schemas: &[Value], json: bool) -> Reply {
    if schemas.is_empty() {
        return Reply::Answer;
    }
    let source = text.trim();
    if !json {
        let mut calls = parse_dsml_tool_calls(source);
        calls.extend(parse_exocode_tool_calls(source, schemas));
        return if calls.is_empty() {
            Reply::Answer
        } else {
            Reply::Calls(calls)
        };
    }
    if source.starts_with("[Tool call:") {
        return historical_inspection(source, schemas);
    }
    if source.starts_with("Tool result:") || source.starts_with("<tool_call") {
        return Reply::Repair;
    }
    // Never treat a simulated transcript as evidence, including when a
    // model continues writing after closing its JSON response.
    if !source.contains("```")
        && !source.contains("~~~")
        && source.lines().any(|line| {
            line.trim_start().starts_with("[Tool call:")
                || line.trim_start().starts_with("Tool result:")
        })
    {
        return Reply::Repair;
    }
    // The controller protocol is an object, either alone or as a final
    // action on its own line. Preserve inline code and documented examples.
    static ENVELOPE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"\{\s*"(?:tools|tool_calls)"\s*:"#).unwrap());
    // Some text gateways add this wrapper even when asked for pure JSON.
    // Unwrap exactly one complete envelope BEFORE testing for adjacent prose.
    // Never promote attributes, nested wrappers or a wrapped bare command.
    let source = if let Some(wrapped) = source.strip_prefix("<escape>") {
        let Some(body) = wrapped.strip_suffix("</escape>").map(str::trim) else {
            return Reply::Repair;
        };
        if ENVELOPE.find(body).is_none_or(|at| at.start() != 0) {
            return Reply::Repair;
        }
        body
    } else {
        source
    };
    let mut body = source;
    let mut mixed = false;
    if let Some(at) = ENVELOPE.find(source) {
        let before = source[..at.start()].trim();
        if !before.is_empty() {
            if !before.matches('`').count().is_multiple_of(2)
                || !before.matches("~~~").count().is_multiple_of(2)
                || before.starts_with(['{', '['])
            {
                return Reply::Answer;
            }
            let lead = before
                .lines()
                .next_back()
                .unwrap_or_default()
                .trim()
                .to_lowercase()
                .replace('’', "'");
            if [
                "example",
                "sample json",
                "illustration",
                "halimbawa",
                "syntax",
                "tutorial",
            ]
            .iter()
            .any(|word| lead.contains(word))
            {
                return Reply::Answer;
            }
            let line_start = source[..at.start()].rsplit_once('\n').map(|(_, tail)| tail);
            if line_start.is_none_or(|tail| !tail.trim().is_empty() || tail.len() > 3) {
                return Reply::Repair;
            }
            if ![
                "let me ",
                "i'll ",
                "i will ",
                "i'm going to ",
                "first, i'll ",
                "checking ",
                "reading ",
                "listing ",
                "inspecting ",
                "titingnan ko ",
                "sisimulan ko ",
                "babasahin ko ",
                "susuriin ko ",
            ]
            .iter()
            .any(|s| lead.starts_with(s))
            {
                return Reply::Repair;
            }
            mixed = true;
            body = &source[at.start()..];
        }
    } else if !source.starts_with('{') && !source.starts_with("<escape") {
        return Reply::Answer;
    }
    let calls = parse_json_tool_calls(body, schemas);
    if calls.is_empty() {
        if ENVELOPE.is_match(body)
            || body.starts_with("<escape")
            || (body.starts_with('{')
                && body.contains("\"name\"")
                && (body.contains("\"input\"") || body.contains("\"arguments\"")))
        {
            return Reply::Repair;
        }
        return Reply::Answer;
    }
    // A mixed turn is ambiguous for mutations. Ask for a clean call instead.
    if mixed
        && calls
            .iter()
            .any(|c| !c["function"]["name"].as_str().is_some_and(inspection))
    {
        return Reply::Repair;
    }
    Reply::Calls(calls)
}
