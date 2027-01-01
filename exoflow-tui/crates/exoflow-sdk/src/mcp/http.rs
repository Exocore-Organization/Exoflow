//! Streamable HTTP client for JSON-RPC requests and client notifications.
//! Server-initiated requests and automatic tool replays are intentionally unsupported.
use super::{MAX_MCP_RESULT_BYTES, MAX_MCP_TOOL_LIST_BYTES, MAX_MCP_TOOLS};
use crate::{Result, SdkError, error::validate_json_size, providers::streaming::Frames};
use reqwest::{Client, Url, header::HeaderValue};
use serde_json::{Value, json};
use std::time::Duration;

pub(super) struct Http {
    client: Client,
    url: Url,
    session: Option<HeaderValue>,
    protocol: Option<String>,
    next: u64,
    pub info: Value,
}

fn decode(v: Value, id: u64) -> Result<Option<Value>> {
    if v["jsonrpc"] != "2.0" {
        return Err(SdkError::new("Expected JSON-RPC 2.0"));
    }
    if v["id"].as_u64() != Some(id) {
        return Ok(None);
    }
    if let Some(e) = v.get("error") {
        return Err(SdkError::new(format!(
            "MCP RPC error {}",
            e["code"].as_i64().unwrap_or(-1)
        )));
    }
    v.get("result")
        .cloned()
        .map(Some)
        .ok_or_else(|| SdkError::new("Missing MCP result"))
}
impl Http {
    pub async fn open(url: Url) -> Result<Self> {
        let mut builder = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(4));
        if matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")) {
            builder = builder.no_proxy();
        }
        let mut h = Self {
            client: builder.build()?,
            url,
            session: None,
            protocol: None,
            next: 0,
            info: Value::Null,
        };
        let init=h.send("initialize",json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"exoflow","version":env!("CARGO_PKG_VERSION")}}),false).await?;
        let Some(version @ ("2025-03-26" | "2025-06-18")) = init["protocolVersion"].as_str() else {
            return Err(SdkError::new("Unsupported MCP protocol version"));
        };
        if !init["capabilities"]["tools"].is_object() {
            return Err(SdkError::new("Server has no MCP tools capability"));
        }
        h.protocol = Some(version.into());
        h.info = init["serverInfo"].clone();
        h.send("notifications/initialized", json!({}), true).await?;
        Ok(h)
    }
    fn headers(&self, mut r: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(s) = &self.session {
            r = r.header("Mcp-Session-Id", s)
        }
        if let Some(v) = &self.protocol {
            r = r.header("MCP-Protocol-Version", v)
        }
        r
    }
    pub async fn close(&self) {
        if self.session.is_some() {
            let _ = self
                .headers(self.client.delete(self.url.clone()))
                .timeout(Duration::from_secs(1))
                .send()
                .await;
        }
    }
    pub async fn list(&mut self) -> Result<Vec<Value>> {
        let mut items = Vec::new();
        let mut params = json!({});
        let mut remaining = MAX_MCP_TOOL_LIST_BYTES;
        for _ in 0..16 {
            let mut page = self.send("tools/list", params, false).await?;
            remaining -= validate_json_size(&page, remaining, "MCP catalog")?;
            let tools = page["tools"]
                .as_array_mut()
                .ok_or_else(|| SdkError::new("Malformed tool catalog"))?;
            if items.len() + tools.len() > MAX_MCP_TOOLS {
                return Err(SdkError::new("MCP catalog exceeds tool limit"));
            }
            items.append(tools);
            match page["nextCursor"].as_str() {
                Some(cursor) if !cursor.is_empty() => params = json!({"cursor":cursor}),
                _ => return Ok(items),
            }
        }
        Err(SdkError::new("Too many MCP catalog pages"))
    }
    pub async fn call(&mut self, name: &str, args: Value) -> Result<Value> {
        self.send("tools/call", json!({"name":name,"arguments":args}), false)
            .await
    }
    async fn send(&mut self, method: &str, params: Value, notify: bool) -> Result<Value> {
        self.next += 1;
        let mut request = json!({"jsonrpc":"2.0","method":method,"params":params});
        if !notify {
            request["id"] = json!(self.next);
        }
        validate_json_size(&request, MAX_MCP_RESULT_BYTES, "MCP request")?;
        let mut response = self
            .headers(self.client.post(self.url.clone()))
            .header("Accept", "application/json, text/event-stream")
            .json(&request)
            .send()
            .await
            .map_err(|_| SdkError::new("MCP endpoint unavailable"))?;
        if !response.status().is_success() {
            return Err(SdkError::new(format!(
                "MCP HTTP {}",
                response.status().as_u16()
            )));
        }
        if method == "initialize" {
            self.session = response.headers().get("Mcp-Session-Id").cloned();
            if let Some(s) = self.session.as_mut() {
                s.set_sensitive(true)
            }
        }
        if notify {
            return Ok(Value::Null);
        }
        let mime = response
            .headers()
            .get("Content-Type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let sse = mime == "text/event-stream";
        if !sse && mime != "application/json" {
            return Err(SdkError::new("Unsupported MCP response content type"));
        }
        let mut frames = Frames::default();
        let mut bytes = vec![];
        let mut n = 0;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| SdkError::new("MCP response interrupted"))?
        {
            n += chunk.len();
            if n > MAX_MCP_RESULT_BYTES {
                return Err(SdkError::new("MCP response exceeds 2 MiB"));
            }
            if sse {
                for data in frames.push(&chunk)? {
                    if let Some(reply) = decode(serde_json::from_str(&data)?, self.next)? {
                        return Ok(reply);
                    }
                }
            } else {
                bytes.extend_from_slice(&chunk)
            }
        }
        if !sse && let Some(reply) = decode(serde_json::from_slice(&bytes)?, self.next)? {
            return Ok(reply);
        }
        Err(SdkError::new("MCP stream ended before matching reply"))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matches_only_expected_response() {
        assert!(
            decode(
                json!({"jsonrpc":"2.0","method":"notifications/progress"}),
                2
            )
            .unwrap()
            .is_none()
        );
        assert!(
            decode(json!({"jsonrpc":"2.0","id":1,"result":{}}), 2)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            decode(json!({"jsonrpc":"2.0","id":2,"result":{"tools":[]}}), 2).unwrap(),
            Some(json!({"tools":[]}))
        );
        let error = decode(
            json!({"jsonrpc":"2.0","id":2,"error":{"code":-32600,"message":"sensitive"}}),
            2,
        )
        .unwrap_err();
        assert!(!error.to_string().contains("sensitive"));
    }
}
