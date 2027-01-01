//! SSE framing operates on bytes so a packet may end inside a codepoint.
use super::{Protocol, Result, SdkError, Value, json};
use crate::api::tool_text::{Reply, Standalone};
use std::collections::BTreeMap;

const MAX_STREAM_BYTES: usize = 16 * 1024 * 1024;
pub(super) const EMPTY_RESPONSE: &str = "Provider returned no answer or tool calls";

#[derive(Default)]
pub(crate) struct Frames {
    line: Vec<u8>,
    data: Vec<u8>,
    after_cr: bool,
}
impl Frames {
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<String>> {
        let mut frames = Vec::new();
        for &b in chunk {
            if self.after_cr && b == b'\n' {
                self.after_cr = false;
                continue;
            }
            self.after_cr = b == b'\r';
            if !matches!(b, b'\r' | b'\n') {
                if self.line.len() + self.data.len() >= 1024 * 1024 {
                    return Err(SdkError::new("SSE frame exceeds 1 MiB"));
                }
                self.line.push(b);
                continue;
            }
            if self.line.is_empty() {
                if !self.data.is_empty() {
                    self.data.pop();
                    let data = String::from_utf8(std::mem::take(&mut self.data))
                        .map_err(|_| SdkError::new("Invalid UTF-8 in stream"))?;
                    if !data.trim().is_empty() {
                        frames.push(data);
                    }
                }
            } else if let Some(value) = self.line.strip_prefix(b"data:") {
                self.data
                    .extend_from_slice(value.strip_prefix(b" ").unwrap_or(value));
                self.data.push(b'\n');
            }
            self.line.clear();
        }
        Ok(frames)
    }
}
/// ExoLlmAI forwards the upstream bytes under an SSE content type even when
/// an upstream ignores stream=true. Detect a complete Chat JSON body before
/// handing bytes to the SSE parser. Never reinterpret a partial SSE as JSON.
pub(super) enum Body {
    Detect,
    Sse(Frames),
    Json(Vec<u8>),
}

impl Body {
    pub fn new(exollmai: bool) -> Self {
        if exollmai {
            Self::Detect
        } else {
            Self::Sse(Frames::default())
        }
    }

    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<String>> {
        match self {
            Self::Detect => {
                let Some(first) = chunk.iter().position(|b| !b.is_ascii_whitespace()) else {
                    return Ok(vec![]);
                };
                *self = if chunk[first] == b'{' {
                    Self::Json(Vec::new())
                } else {
                    Self::Sse(Frames::default())
                };
                self.push(&chunk[first..])
            }
            Self::Sse(frames) => frames.push(chunk),
            Self::Json(bytes) => {
                if bytes.len().saturating_add(chunk.len()) > MAX_STREAM_BYTES {
                    return Err(SdkError::new("Provider response exceeds 16 MiB"));
                }
                bytes.extend_from_slice(chunk);
                Ok(vec![])
            }
        }
    }

    pub fn eof(&mut self, decoder: &mut Decoder) -> Result<Vec<String>> {
        match self {
            Self::Detect => {
                // Clean HTTP EOF before the first non-whitespace byte.
                decoder.done = true;
                Ok(vec![])
            }
            Self::Sse(_) => Ok(vec![]),
            Self::Json(bytes) => {
                Ok(vec![String::from_utf8(std::mem::take(bytes)).map_err(
                    |_| SdkError::new("Invalid UTF-8 in provider response"),
                )?])
            }
        }
    }
}

#[derive(Default)]
struct Call {
    id: String,
    name: String,
    args: String,
}
#[derive(Default)]
pub(super) struct Decoder {
    calls: BTreeMap<u64, Call>,
    pub done: bool,
    pub usage: Value,
    bytes: usize,
    has_text: bool,
    thinking: bool,
    text_tools: Option<Standalone>,
}
impl Decoder {
    pub fn new(text_tools: bool) -> Self {
        Self {
            text_tools: text_tools.then(Standalone::default),
            ..Self::default()
        }
    }
    fn call(
        &mut self,
        idx: u64,
        id: &Value,
        name: &Value,
        arguments: &Value,
        replace: bool,
    ) -> Result<()> {
        if idx > 1024 || self.calls.len() >= 128 && !self.calls.contains_key(&idx) {
            return Err(SdkError::new("Too many tool calls"));
        }
        let c = self.calls.entry(idx).or_default();
        if let Some(id) = id.as_str().filter(|s| !s.is_empty()) {
            c.id = id.into()
        }
        if let Some(name) = name.as_str().filter(|s| !s.is_empty()) {
            c.name = name.into()
        }
        // Chat deltas can carry an already-parsed arguments object. Discarding
        // it would silently turn an invocation with a path into a call with {}.
        let serialized;
        let arg = match arguments {
            Value::Null => None,
            Value::String(text) => Some(text.as_str()),
            Value::Object(_) => {
                serialized = arguments.to_string();
                Some(serialized.as_str())
            }
            _ => return Err(SdkError::new("Invalid tool arguments")),
        };
        if let Some(arg) = arg {
            if replace {
                c.args.clear()
            }
            if c.args.len() + arg.len() > 256 * 1024 {
                return Err(SdkError::new("Tool arguments exceed 256 KiB"));
            }
            c.args.push_str(arg)
        }
        Ok(())
    }
    pub fn feed(&mut self, p: Protocol, frame: &str) -> Result<Vec<Value>> {
        if self.done {
            return Ok(vec![]);
        }
        self.bytes = self.bytes.saturating_add(frame.len());
        if self.bytes > MAX_STREAM_BYTES {
            return Err(SdkError::new("Stream limit exceeded"));
        }
        if frame.trim() == "[DONE]" {
            self.done = true;
            return Ok(vec![]);
        }
        let mut v: Value =
            serde_json::from_str(frame).map_err(|_| SdkError::new("Malformed provider event"))?;
        if !v["error"].is_null() {
            return Err(SdkError::new("Provider returned an error event"));
        }
        let mut text = None;
        let joined;
        let mut events = Vec::new();
        match p {
            Protocol::Chat | Protocol::Exocore => {
                if crate::api::take_reasoning(&mut v) && !self.thinking {
                    events.push(json!({"type":"thinking"}));
                    self.thinking = true;
                }
                if !v["usage"].is_null() {
                    self.usage = v["usage"].clone()
                }
                let c = &v["choices"][0];
                let delta = if c["message"].is_object() {
                    self.done = true;
                    &c["message"]
                } else {
                    &c["delta"]
                };
                // Some Chat backends send typed parts. Never promote a
                // reasoning block or arbitrary metadata to visible prose.
                text = if let Some(parts) = delta["content"].as_array() {
                    joined = parts
                        .iter()
                        .filter(|part| {
                            matches!(part["type"].as_str(), Some("text" | "output_text"))
                        })
                        .filter_map(|part| part["text"].as_str())
                        .collect::<String>();
                    Some(joined.as_str())
                } else {
                    delta["content"].as_str()
                };
                if text.is_none_or(str::is_empty) && !delta["refusal"].is_null() {
                    text = Some(
                        delta["refusal"]
                            .as_str()
                            .filter(|s| !s.trim().is_empty())
                            .ok_or_else(|| SdkError::new("Provider declined the request"))?,
                    );
                }
                if self.text_tools.is_some()
                    && (delta["refusal"].is_string()
                        || !matches!(
                            c["finish_reason"].as_str(),
                            None | Some("stop" | "end_turn" | "tool_calls")
                        ))
                {
                    return Err(SdkError::new("Text-only generation did not complete"));
                }
                if !delta["tool_calls"].is_null() && !delta["tool_calls"].is_array() {
                    return Err(SdkError::new("Malformed provider tool calls"));
                }
                if let Some(calls) = delta["tool_calls"].as_array() {
                    if self.text_tools.is_some() && !calls.is_empty() {
                        return Err(SdkError::new(
                            "Unexpected native call from a text-only model",
                        ));
                    }
                    for (i, t) in calls.iter().enumerate() {
                        self.call(
                            t["index"].as_u64().unwrap_or(i as u64),
                            &t["id"],
                            &t["function"]["name"],
                            &t["function"]["arguments"],
                            false,
                        )?;
                    }
                }
                if c["finish_reason"] == "tool_calls"
                    && self.calls.is_empty()
                    && self.text_tools.is_none()
                {
                    return Err(SdkError::new(
                        "Provider ended without the declared tool call",
                    ));
                }
                if matches!(
                    c["finish_reason"].as_str(),
                    Some("length" | "content_filter")
                ) {
                    return Err(SdkError::new("Provider ended generation early"));
                }
            }
            Protocol::Anthropic => {
                let i = v["index"].as_u64().unwrap_or_default();
                let block = &v["content_block"];
                match v["type"].as_str().unwrap_or_default() {
                    "message_start" => self.usage = v["message"]["usage"].clone(),
                    "content_block_start" if block["type"] == "tool_use" => {
                        self.call(i, &block["id"], &block["name"], &Value::Null, false)?
                    }
                    "content_block_delta" if v["delta"]["type"] == "text_delta" => {
                        text = v["delta"]["text"].as_str()
                    }
                    "content_block_delta" if v["delta"]["type"] == "input_json_delta" => self
                        .call(
                            i,
                            &Value::Null,
                            &Value::Null,
                            &v["delta"]["partial_json"],
                            false,
                        )?,
                    "message_delta" => {
                        if v["delta"]["stop_reason"] == "max_tokens" {
                            return Err(SdkError::new("Anthropic output limit reached"));
                        }
                        if let Some(u) = v["usage"].as_object() {
                            for (k, x) in u {
                                self.usage[k] = x.clone()
                            }
                        }
                    }
                    "message_stop" => self.done = true,
                    _ => {}
                }
            }
            Protocol::Responses => {
                let i = v["output_index"].as_u64().unwrap_or_default();
                let item = &v["item"];
                match v["type"].as_str().unwrap_or_default() {
                    "response.output_text.delta" | "response.refusal.delta" => {
                        text = v["delta"].as_str()
                    }
                    "response.output_item.added" if item["type"] == "function_call" => self.call(
                        i,
                        &item["call_id"],
                        &item["name"],
                        &item["arguments"],
                        false,
                    )?,
                    "response.function_call_arguments.delta" => {
                        self.call(i, &Value::Null, &Value::Null, &v["delta"], false)?
                    }
                    "response.function_call_arguments.done" => {
                        self.call(i, &Value::Null, &Value::Null, &v["arguments"], true)?
                    }
                    "response.completed" => {
                        self.done = true;
                        self.usage = v["response"]["usage"].clone()
                    }
                    "response.failed" | "response.incomplete" | "error" => {
                        return Err(SdkError::new("Responses stream did not complete"));
                    }
                    _ => {}
                }
            }
        }
        if let Some(text) = text.filter(|s| !s.is_empty()) {
            self.thinking = false;
            self.has_text |= !text.trim().is_empty();
            let text = if let Some(reply) = &mut self.text_tools {
                reply.push(text)?
            } else {
                text
            };
            if text.is_empty() {
                return Ok(events);
            }
            events.push(
                json!({"type":"content_block_delta","delta":{"type":"text_delta","text":text}}),
            );
        }
        Ok(events)
    }
    pub fn empty(&self) -> bool {
        self.done && !self.has_text && self.calls.is_empty()
    }

    // The gateway emits one cumulative usage event per logical request.
    // Count both attempts when the backend reported the respective counters.
    pub fn include_previous_usage(&mut self, previous: &Value) {
        if !previous.is_object() {
            return;
        }
        for field in [
            "/prompt_tokens",
            "/completion_tokens",
            "/total_tokens",
            "/prompt_tokens_details/cached_tokens",
            "/completion_tokens_details/reasoning_tokens",
        ] {
            if let Some(prior) = previous.pointer(field).and_then(Value::as_u64)
                && let Some(current) = self.usage.pointer_mut(field)
                && let Some(n) = current.as_u64()
            {
                *current = json!(n.saturating_add(prior));
            }
        }
    }

    pub fn finish(mut self, tools: &[Value]) -> Result<Vec<Value>> {
        if !self.done {
            return Err(SdkError::new(
                "Provider disconnected before the final event",
            ));
        }
        if self.empty() {
            return Err(SdkError::new(EMPTY_RESPONSE));
        }
        let mut events = Vec::new();
        if let Some(text) = self.text_tools.take() {
            match text.finish(tools) {
                (Reply::Answer, remaining) if !remaining.is_empty() => events.push(
                    json!({"type":"content_block_delta","delta":{"type":"text_delta","text":remaining}})
                ),
                (Reply::Answer, _) => {},
                (Reply::Repair, _) => events.push(json!({"type":"message_delta","finish_reason":"invalid_tool_call"})),
                (Reply::Calls(calls), _) => {
                    for (i,t) in calls.into_iter().enumerate() {
                        self.call(i as u64, &t["id"], &t["function"]["name"], &t["function"]["arguments"], false)?;
                    }
                }
            }
        }
        for (i, mut c) in self.calls {
            if c.args.is_empty() {
                c.args = "{}".into()
            }
            if c.id.is_empty()
                || c.name.is_empty()
                || !matches!(serde_json::from_str::<Value>(&c.args), Ok(Value::Object(_)))
            {
                return Err(SdkError::new("Invalid or incomplete tool call"));
            }
            events.push(json!({"type":"content_block_start","index":i,"content_block":{"type":"tool_use","id":c.id,"name":c.name}}));
            events.push(json!({"type":"content_block_delta","index":i,"delta":{"type":"input_json_delta","partial_json":c.args}}));
            events.push(json!({"type":"content_block_stop","index":i}));
        }
        if self.usage.is_object() {
            events.push(json!({"type":"message_delta","usage":self.usage}))
        }
        events.push(json!({"type":"message_stop"}));
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chat_and_exocore_report_activity_without_reasoning_text() {
        for protocol in [Protocol::Chat, Protocol::Exocore] {
            let mut decoder = Decoder::default();
            let markers = decoder
                .feed(
                    protocol,
                    r#"{"choices":[{"delta":{"reasoning":"private"}}]}"#,
                )
                .unwrap();
            assert_eq!(markers, [json!({"type":"thinking"})]);
            assert!(
                decoder
                    .feed(
                        protocol,
                        r#"{"choices":[{"delta":{"reasoning_content":"more"}}]}"#
                    )
                    .unwrap()
                    .is_empty()
            );
            let answer = decoder
                .feed(
                    protocol,
                    r#"{"choices":[{"message":{"content":"answer","reasoning":"private"}}]}"#,
                )
                .unwrap();
            assert_eq!(answer[0]["delta"]["text"], "answer");
            assert!(decoder.finish(&[]).is_ok());
        }
    }

    fn chat_piece(piece: &str) -> String {
        json!({"choices":[{"delta":{"content":piece}}]}).to_string()
    }

    #[test]
    fn text_tools_must_be_one_complete_allowed_envelope() {
        let schemas = crate::tools::get_tool_definitions();
        let action = r#"{"tools":[{"name":"read-exocore","input":{"filePath":"notes.txt"}}]}"#;
        for split in 0..=action.len() {
            let mut decoder = Decoder::new(true);
            for part in [&action[..split], &action[split..]] {
                assert!(
                    decoder
                        .feed(Protocol::Chat, &chat_piece(part))
                        .unwrap()
                        .is_empty()
                );
            }
            decoder.feed(Protocol::Chat, "[DONE]").unwrap();
            let events = decoder.finish(&schemas).unwrap();
            assert_eq!(events.len(), 4);
            assert_eq!(events[0]["content_block"]["name"], "read-exocore");
            assert_eq!(
                events[1]["delta"]["partial_json"],
                r#"{"filePath":"notes.txt"}"#
            );
        }
        for bad in [
            format!("I'll check.\n{action}"),
            format!("{action}\nTool result: invented"),
            r#"{"name":"read-exocore","input":{"filePath":"notes.txt"}}"#.into(),
            r#"{"tools":[{"name":"read-exocore","input":{}}]}"#.into(),
            r#"{"tools":[{"name":"tree","input":{}},{"name":"missing","input":{}}]}"#.into(),
            action[..action.len() - 1].to_string(),
        ] {
            let mut decoder = Decoder::new(true);
            decoder.feed(Protocol::Chat, &chat_piece(&bad)).unwrap();
            decoder.feed(Protocol::Chat, "[DONE]").unwrap();
            let events = decoder.finish(&schemas).unwrap();
            assert_eq!(
                events[0]["finish_reason"], "invalid_tool_call",
                "{events:?}"
            );
            assert_eq!(events.len(), 2);
        }
        let mut d = Decoder::new(true);
        d.feed(Protocol::Chat, &chat_piece(action)).unwrap();
        assert!(d.finish(&schemas).is_err());
        let mut d = Decoder::new(true);
        d.feed(Protocol::Chat, &chat_piece(action)).unwrap();
        assert!(
            d.feed(
                Protocol::Chat,
                r#"{"choices":[{"finish_reason":"length"}]}"#
            )
            .is_err()
        );
    }

    #[test]
    fn text_tool_examples_never_execute_and_ordinary_text_streams() {
        let schemas = crate::tools::get_tool_definitions();
        let action = r#"{"tools":[{"name":"tree-exocore","input":{}}]}"#;
        for example in [
            format!("<box-table-exocore>\nName | Input\ntree | {action}\n</box-table-exocore>"),
            format!("~~~json\n{action}\n~~~"),
            format!("Example:\n{action}"),
        ] {
            let mut d = Decoder::new(true);
            let intro = d.feed(Protocol::Chat, &chat_piece("Docs\n")).unwrap();
            assert_eq!(intro[0]["delta"]["text"], "Docs\n");
            let mut events = d.feed(Protocol::Chat, &chat_piece(&example)).unwrap();
            d.feed(Protocol::Chat, "[DONE]").unwrap();
            events.extend(d.finish(&schemas).unwrap());
            assert!(events.iter().all(|e| e["type"] != "content_block_start"));
            let text: String = events
                .iter()
                .filter_map(|e| e["delta"]["text"].as_str())
                .collect();
            assert_eq!(text, example);
        }
    }

    #[test]
    fn utf8_at_every_split() {
        let bytes = ": ping\r\ndata: {\"text\":\r\ndata: \"界🦊\"}\r\n\r\n".as_bytes();
        for n in 0..=bytes.len() {
            let mut f = Frames::default();
            let mut rows = f.push(&bytes[..n]).unwrap();
            rows.extend(f.push(&bytes[n..]).unwrap());
            assert_eq!(rows, ["{\"text\":\n\"界🦊\"}"])
        }
    }
    #[test]
    fn never_execute_after_disconnect() {
        let mut d = Decoder::default();
        d.feed(Protocol::Responses,r#"{"type":"response.output_item.added","item":{"name":"read","call_id":"c","type":"function_call"}}"#).unwrap();
        assert!(d.finish(&[]).is_err());
    }
    #[test]
    fn responses_tool_call_reassembled_once() {
        let mut d = Decoder::default();
        for item in [
            json!({"type":"response.output_item.added","item":{"type":"function_call","call_id":"c","name":"read"}}),
            json!({"type":"response.function_call_arguments.delta","delta":"{"}),
            json!({"type":"response.function_call_arguments.delta","delta":"}"}),
            json!({"type":"response.function_call_arguments.done","arguments":"{}"}),
            json!({"type":"response.completed","response":{"usage":{"total_tokens":80}}}),
        ] {
            d.feed(Protocol::Responses, &item.to_string()).unwrap();
        }
        let events = d.finish(&[]).unwrap();
        assert_eq!(events[1]["delta"]["partial_json"], "{}");
        assert_eq!(events[3]["usage"]["total_tokens"], 80);
    }
    #[test]
    fn anthropic_usage_is_cumulative() {
        let mut d = Decoder::default();
        for v in [
            json!({"type":"message_start","message":{"usage":{"input_tokens":5,"output_tokens":1}}}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_a","name":"read"}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{"}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"}"}}),
            json!({"type":"message_delta","usage":{"output_tokens":3}}),
            json!({"type":"message_stop"}),
        ] {
            d.feed(Protocol::Anthropic, &v.to_string()).unwrap();
        }
        let events = d.finish(&[]).unwrap();
        assert_eq!(
            events[3]["usage"],
            json!({"input_tokens":5,"output_tokens":3})
        );
    }
    #[test]
    fn chat_accepts_final_usage_only_frames() {
        let mut d = Decoder::default();
        let parts = d
            .feed(
                Protocol::Chat,
                r#"{"choices":[{"delta":{"content":"hi"}}]}"#,
            )
            .unwrap();
        assert_eq!(parts[0]["delta"]["text"], "hi");
        d.feed(
            Protocol::Chat,
            r#"{"choices":[],"usage":{"total_tokens":10}}"#,
        )
        .unwrap();
        d.feed(Protocol::Chat, "[DONE]").unwrap();
        assert_eq!(d.finish(&[]).unwrap()[0]["usage"]["total_tokens"], 10);
    }
}
