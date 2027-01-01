use std::time::Duration;

use reqwest::Client;
use serde_json::Value;
use tokio::time::timeout;

use super::base::ToolContext;
use crate::error::{Result, SdkError};

const MAX_WIKI_BYTES: usize = 2 * 1024 * 1024;
const MAX_WIKI_QUERY_CHARS: usize = 4096;

pub(super) async fn wikipedia(input: Value, context: Option<&ToolContext>) -> Result<String> {
    let query = input
        .get("query")
        .map(|value| match value {
            Value::String(text) => text.trim().to_owned(),
            Value::Null => String::new(),
            other => other.to_string(),
        })
        .unwrap_or_default();
    if query.is_empty() {
        return Ok("Error: query is required".into());
    }
    if query.chars().count() > MAX_WIKI_QUERY_CHARS {
        return Ok("Error: query exceeds the 4096-character limit".into());
    }
    let cancellation = context
        .map(|ctx| ctx.cancellation.clone())
        .unwrap_or_default();
    let run = timeout(Duration::from_secs(20), async {
        let search_url = format!("https://en.wikipedia.org/w/api.php?action=query&list=search&srlimit=3&format=json&srsearch={}", encode(&query));
        let search = get_json(&search_url, &cancellation).await?;
        let results = search.pointer("/query/search").and_then(Value::as_array).cloned().unwrap_or_default();
        if results.is_empty() { return Ok::<String, SdkError>(super::tool_text(&format!("Wikipedia: \"{query}\""), &format!("query: \"{query}\" | 0 results"), "No results found.")); }
        let top_title = results[0].get("title").and_then(Value::as_str).unwrap_or(&query).to_owned();
        let mut output = Vec::new();
        for (index, item) in results.iter().take(3).enumerate() {
            let title = item.get("title").and_then(Value::as_str).unwrap_or("Untitled");
            let description = item.get("description").and_then(Value::as_str).filter(|value| !value.is_empty());
            let snippet = item.get("snippet").and_then(Value::as_str).map(strip_tags).unwrap_or_default();
            output.push(format!("[{}] {title}", index + 1));
            if let Some(description) = description { output.push(format!("    {description}")); }
            if !snippet.is_empty() { output.push(format!("    {snippet}")); }
        }
        let encoded_title = encode(&top_title.replace(' ', "_"));
        let summary_url = format!("https://en.wikipedia.org/api/rest_v1/page/summary/{encoded_title}");
        match get_json(&summary_url, &cancellation).await {
            Ok(summary) => {
                let extract = summary.get("extract").and_then(Value::as_str).map(strip_tags).unwrap_or_default();
                let extract: String = extract.chars().take(4000).collect();
                let page = summary.pointer("/content_urls/desktop/page").and_then(Value::as_str)
                    .map(str::to_owned).unwrap_or_else(|| format!("https://en.wikipedia.org/wiki/{encoded_title}"));
                output.push(String::new());
                output.push(format!("Summary: {}", if extract.is_empty() { "(No summary available)" } else { &extract }));
                output.push(format!("Article: {page}"));
            }
            Err(_) => {
                output.push(format!("Summary unavailable for \"{top_title}\"."));
                output.push(format!("Article: https://en.wikipedia.org/wiki/{encoded_title}"));
            }
        }
        let text = output.join("\n");
        let text = if text.chars().count() > 8000 { text.chars().take(8000).collect::<String>() + ".. (truncated)" } else { text };
        Ok(super::tool_text(&format!("Wikipedia: \"{query}\""), &format!("query: \"{query}\" | top {} results", results.len().min(3)), &text))
    }).await;
    match run {
        Err(_) => Ok("Error searching Wikipedia: request timed out".into()),
        Ok(Err(error)) => Ok(format!("Error searching Wikipedia: {error}")),
        Ok(Ok(value)) => Ok(value),
    }
}

async fn get_json(
    url: &str,
    cancellation: &tokio_util::sync::CancellationToken,
) -> crate::error::Result<Value> {
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(SdkError::from)?;
    let request = client.get(url).header(
        reqwest::header::USER_AGENT,
        "ExoFlow/1.0 (Wikipedia lookup)",
    );
    let response = tokio::select! {
        _ = cancellation.cancelled() => return Err(SdkError::new("request cancelled")),
        response = request.send() => response.map_err(SdkError::from)?,
    };
    if !response.status().is_success() {
        return Err(SdkError::new(format!(
            "Wikipedia returned HTTP {}",
            response.status().as_u16()
        )));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_WIKI_BYTES as u64)
    {
        return Err(SdkError::new("Wikipedia response exceeded the 2 MiB limit"));
    }
    let mut stream = response.bytes_stream();
    use futures_util::StreamExt;
    let mut bytes = Vec::new();
    while let Some(chunk) = tokio::select! {
        _ = cancellation.cancelled() => return Err(SdkError::new("request cancelled")),
        item = stream.next() => item,
    } {
        let chunk = chunk.map_err(SdkError::from)?;
        if bytes.len().saturating_add(chunk.len()) > MAX_WIKI_BYTES {
            return Err(SdkError::new("Wikipedia response exceeded the 2 MiB limit"));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(serde_json::from_slice(&bytes)?)
}

fn strip_tags(text: &str) -> String {
    let stripped = regex::Regex::new(r"(?is)<[^>]*>")
        .unwrap()
        .replace_all(text, " ");
    stripped
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}
