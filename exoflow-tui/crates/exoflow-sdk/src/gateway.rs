use std::{collections::BTreeMap, pin::Pin, time::Duration};

use async_stream::stream;
use futures_core::Stream;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::{
    api::{ExocodeApi, OpenAiRequest},
    config::get_exocore_models,
    error::{Result, SdkError},
};

const MAX_CLOUD_RETRIES: usize = 10;
const CLOUD_RETRY_BASE: Duration = Duration::from_secs(10);
const CLOUD_RETRY_MAX: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub struct GatewayOptions {
    pub signal: CancellationToken,
    /// Optional interactive handler. Headless requests never wait for input.
    pub exollmai_login: Option<crate::providers::exollmai::LoginHandler>,
    pub exocore_api_key: Option<String>,
    pub max_retries: Option<usize>,
    pub max_tokens: Option<u32>,
    pub tool_choice: Option<Value>,
    pub reasoning_effort: Option<String>,
    /// Emit a payload-free thinking event when the service reports reasoning activity.
    pub thinking: bool,
}

impl Default for GatewayOptions {
    fn default() -> Self {
        Self {
            signal: CancellationToken::new(),
            exollmai_login: None,
            exocore_api_key: None,
            max_retries: None,
            max_tokens: None,
            tool_choice: None,
            reasoning_effort: None,
            thinking: false,
        }
    }
}

pub type GatewayStream = Pin<Box<dyn Stream<Item = Result<Value>> + Send>>;

pub fn chat_stream(
    model: impl Into<String>,
    messages: Vec<Value>,
    system: Value,
    tools: Vec<Value>,
    options: GatewayOptions,
) -> GatewayStream {
    let model = model.into();
    if model.starts_with("custom/")
        && let Some(provider) = crate::providers::find(&model)
    {
        return provider.stream(
            serialize_messages(&messages, false),
            system.as_str().unwrap_or_default().to_owned(),
            tools,
            options,
        );
    }
    Box::pin(stream! {
        if options.signal.is_cancelled() { yield Err(SdkError::new("request cancelled")); return; }
        let is_ollama = model.starts_with("ollama/") || model.starts_with("ollama:");
        if !is_ollama && !get_exocore_models().contains(&model) {
            yield Err(SdkError::new(format!("Model '{model}' is not in the configured model catalog.")));
            return;
        }

        let api = if is_ollama {
            match ExocodeApi::new(Some("http://localhost:11434"), Some("ollama")) {
                Ok(api) => api,
                Err(error) => { yield Err(error); return; }
            }
        } else {
            let api_key = options.exocore_api_key.clone().or_else(|| std::env::var("EXOCODE_API_KEY").ok()).unwrap_or_else(|| "exocode".into());
            match ExocodeApi::new(None, Some(&api_key)) {
                Ok(api) => api,
                Err(error) => { yield Err(error); return; }
            }
        };

        let final_model = if is_ollama {
            model.trim_start_matches("ollama/").trim_start_matches("ollama:").to_owned()
        } else {
            model.clone()
        };
        let system_text = if system.is_null() { String::new() }
            else if let Some(text) = system.as_str() { text.to_owned() }
            else if let Some(items) = system.as_array() { items.iter().map(|item| item.get("text").and_then(Value::as_str).unwrap_or_else(|| if item.is_string() { item.as_str().unwrap_or("") } else { "" })).collect::<Vec<_>>().join("\n") }
            else { system.to_string() };
        let final_messages = prepare_request_messages(&messages, &system_text, &final_model, !tools.is_empty());
        let mut request = OpenAiRequest::new(final_model, final_messages);
        request.tools = (!tools.is_empty()).then_some(tools.clone());
        request.stream = Some(true);
        request.tool_choice = options.tool_choice.clone();
        if let Some(name) = request.tool_choice.as_mut().and_then(|choice| choice.pointer_mut("/function/name"))
            && let Some(local) = name.as_str() {
            *name = json!(crate::tools::wire_name(local));
        }
        if let Some(max_tokens) = options.max_tokens { request.extra.insert("max_tokens".into(), json!(max_tokens)); }
        else if !tools.is_empty() { request.extra.insert("max_tokens".into(), json!(1200)); }
        let events = exocore_events(api, request, options);
        tokio::pin!(events);
        while let Some(event) = events.next().await {
            yield event;
        }
    })
}

pub(crate) fn exocore_events(
    api: ExocodeApi,
    mut request: OpenAiRequest,
    options: GatewayOptions,
) -> impl Stream<Item = Result<Value>> + Send {
    stream! {
        if options.thinking { request.extra.insert("include_thinking".into(), Value::Bool(true)); }

        let max_retries = options.max_retries.unwrap_or(MAX_CLOUD_RETRIES).min(MAX_CLOUD_RETRIES);
        let mut attempt = 0usize;
        loop {
            if options.signal.is_cancelled() { yield Err(SdkError::new("request cancelled")); return; }
            let mut api_stream = api.chat_stream(request.clone(), Some(options.signal.clone()), None);
            let mut active_tools = BTreeMap::<usize, String>::new();
            let mut failed = None;let mut received=false;
            while let Some(next) = api_stream.next().await {
                match next {
                    Err(error) => { failed = Some(error); break; }
                    Ok(chunk) => {
                        if chunk["type"]=="rate_limit"{yield Ok(chunk);received=true;continue}
                        if chunk["type"]=="context_reduced" { yield Ok(chunk); continue; }
                        if chunk["type"]=="thinking" {
                            if options.thinking { yield Ok(json!({"type":"thinking"})); }
                            continue;
                        }
                        received=true;
                        let Some(choice) = chunk.pointer("/choices/0") else {
                            if chunk["usage"].is_object(){yield Ok(json!({"type":"message_delta","usage":chunk["usage"]}))}
                            continue;
                        };
                        let delta = choice.get("delta").cloned().unwrap_or_else(|| json!({}));
                        if let Some(text) = delta.get("content").and_then(Value::as_str).filter(|text| !text.is_empty()) {
                            yield Ok(json!({"type":"content_block_delta","delta":{"type":"text_delta","text":text}}));
                        }
                        if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
                            for call in calls {
                                let index = call.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                                let id = call.get("id").and_then(Value::as_str).unwrap_or("").to_owned();
                                let function = call.get("function").unwrap_or(&Value::Null);
                                if let Some(name) = function.get("name").and_then(Value::as_str) {
                                    active_tools.insert(index, id.clone());
                                    yield Ok(json!({"type":"content_block_start","index":index,"content_block":{"type":"tool_use","id":id,"name":name}}));
                                }
                                if let Some(arguments) = function.get("arguments").and_then(Value::as_str).filter(|text| !text.is_empty()) {
                                    yield Ok(json!({"type":"content_block_delta","index":index,"delta":{"type":"input_json_delta","partial_json":arguments}}));
                                }
                            }
                        }
                        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
                            if !active_tools.is_empty() {
                                for index in active_tools.keys() { yield Ok(json!({"type":"content_block_stop","index":index})); }
                                active_tools.clear();
                            }
                            yield Ok(json!({"type":"message_delta","usage":chunk.get("usage").cloned().unwrap_or_else(|| json!({})),"finish_reason":reason}));
                            yield Ok(json!({"type":"message_stop"}));
                        }
                    }
                }
            }
            if let Some(error) = failed {
                let retryable = is_retryable_cloud_error(&error.0);
                if !received && retryable && attempt < max_retries {
                    attempt += 1;
                    let delay = cloud_retry_delay(attempt);
                    let mut remaining = delay.as_secs();
                    while remaining > 0 {
                        yield Ok(json!({"type":"retry","attempt":attempt,"maxRetries":max_retries,"delay":Duration::from_secs(remaining).as_millis(),"error":error.0}));
                        tokio::select! {
                            _ = options.signal.cancelled() => { yield Err(SdkError::new("request cancelled")); return; },
                            _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                        }
                        remaining -= 1;
                    }
                    continue;
                }
                yield Err(error);
            }
            return;
        }
    }
}

fn prepare_request_messages(
    messages: &[Value],
    system_text: &str,
    _model: &str,
    _has_tools: bool,
) -> Vec<Value> {
    let openai_messages = serialize_messages(messages, false);
    let mut final_messages = if system_text.trim().is_empty() {
        Vec::new()
    } else {
        vec![json!({"role":"system","content":system_text})]
    };
    final_messages.extend(openai_messages);
    final_messages
}

#[allow(non_snake_case)]
pub fn chatStream(
    model: impl Into<String>,
    messages: Vec<Value>,
    system: Value,
    tools: Vec<Value>,
    options: GatewayOptions,
) -> GatewayStream {
    chat_stream(model, messages, system, tools, options)
}

fn serialize_messages(messages: &[Value], keep_images: bool) -> Vec<Value> {
    let mut output = Vec::with_capacity(messages.len());
    for message in messages {
        let role = message
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("user");
        if role == "tool" {
            output.push(json!({"role":"tool","tool_call_id":message.get("tool_call_id").or_else(|| message.get("tool_use_id")).and_then(Value::as_str).unwrap_or(""),"content":stringify(message.get("content").unwrap_or(&Value::Null))}));
            continue;
        }
        let calls = message
            .get("tool_calls")
            .and_then(Value::as_array)
            .map(|calls| calls.iter().map(serialize_tool_call).collect::<Vec<_>>());
        if let Some(parts) = message.get("content").and_then(Value::as_array) {
            // Keep text and images in the same user turn. The request builder
            // rejects the turn if the selected model cannot accept an image.
            if keep_images && role == "user" && parts.iter().any(|v| v["type"] == "image_url") {
                output.push(json!({"role":role,"content":parts}));
                continue;
            }
            for part in parts {
                if part.get("type").and_then(Value::as_str) == Some("tool_result") {
                    output.push(json!({"role":"tool","tool_call_id":part.get("tool_use_id").and_then(Value::as_str).unwrap_or(""),"content":stringify(part.get("content").unwrap_or(&Value::Null))}));
                    continue;
                }
                let content = if part.get("type").and_then(Value::as_str) == Some("image_url") {
                    part.clone()
                } else if let Some(text) = part.get("text") {
                    text.clone()
                } else {
                    Value::String(stringify(part))
                };
                let mut serialized = json!({"role":role,"content":content});
                if role == "assistant"
                    && let Some(calls) = &calls
                {
                    serialized["tool_calls"] = json!(calls);
                }
                output.push(serialized);
            }
        } else {
            let mut serialized = json!({"role":role,"content":if message.get("content").is_some_and(Value::is_string) { message["content"].clone() } else { Value::String(stringify(message.get("content").unwrap_or(&Value::Null))) }});
            if role == "assistant"
                && let Some(calls) = calls
            {
                serialized["tool_calls"] = json!(calls);
            }
            output.push(serialized);
        }
    }
    output
}

fn serialize_tool_call(call: &Value) -> Value {
    let function = call.get("function").unwrap_or(call);
    let arguments = function
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| call.get("input").cloned().unwrap_or_else(|| json!({})));
    json!({"id":call.get("id").cloned().unwrap_or(Value::Null),"type":"function","function":{"name":function.get("name").or_else(|| call.get("name")).and_then(Value::as_str).map(crate::tools::wire_name),"arguments":if arguments.is_string() { arguments } else { Value::String(arguments.to_string()) }}})
}

fn stringify(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string())
}

fn status_from_error(message: &str) -> Option<u16> {
    regex::Regex::new(r"API error\s+(\d+)")
        .ok()?
        .captures(message)
        .and_then(|capture| capture[1].parse().ok())
}

fn is_retryable_cloud_error(message: &str) -> bool {
    if let Some(status) = status_from_error(message) {
        if [400, 401, 403, 404].contains(&status) {
            return false;
        }
        if status == 429 || status >= 500 {
            return true;
        }
    }
    let lower = message.to_ascii_lowercase();
    [
        "rate limit",
        "too many requests",
        "temporar",
        "timeout",
        "timed out",
        "socket",
        "network",
        "error sending request",
        "fetch failed",
        "econnreset",
        "etimedout",
        "empty response",
        "thinking but no final answer",
    ]
    .iter()
    .any(|word| lower.contains(word))
}

fn cloud_retry_delay(attempt: usize) -> Duration {
    let multiplier = 1u32
        .checked_shl(attempt.saturating_sub(1) as u32)
        .unwrap_or(u32::MAX);
    CLOUD_RETRY_BASE
        .saturating_mul(multiplier)
        .min(CLOUD_RETRY_MAX)
}

#[cfg(test)]
mod gateway_tests {
    use super::*;

    #[test]
    fn print_style_request_preserves_real_user_message() {
        let messages = [json!({"role":"user","content":[{"type":"text","text":"hello"}]})];
        let prepared = prepare_request_messages(&messages, "", "ollama/llama3", false);
        assert_eq!(prepared.len(), 1);
        assert_eq!(
            prepared[0].get("role").and_then(Value::as_str),
            Some("user")
        );
        let content = prepared[0].get("content").and_then(Value::as_str).unwrap();
        assert_eq!(content, "hello");
    }

    #[test]
    fn normal_request_keeps_its_system_message_first() {
        let messages = [json!({"role":"user","content":"hello"})];
        let prepared = prepare_request_messages(&messages, "system prompt", "chatgpt-free", true);
        assert_eq!(
            prepared[0],
            json!({"role":"system","content":"system prompt"})
        );
        assert_eq!(
            prepared[1].get("role").and_then(Value::as_str),
            Some("user")
        );
        let content = prepared[1].get("content").and_then(Value::as_str).unwrap();
        assert_eq!(content, "hello");
    }
}
