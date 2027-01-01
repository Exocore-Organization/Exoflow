pub mod exomotion;
mod http;
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
    time::Duration,
};

use rmcp::{
    ServiceExt,
    model::CallToolRequestParams,
    service::{RoleClient, RunningService},
    transport::TokioChildProcess,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokio::{process::Command, sync::Mutex};

use crate::{
    error::{Result, SdkError, validate_json_size},
    tools::ToolContext,
};

const MCP_OPERATION_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_MCP_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_MCP_RESULT_BYTES: usize = 2 * 1024 * 1024;
const MAX_MCP_TOOLS: usize = 500;
const MAX_MCP_TOOL_LIST_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerConfig {
    #[serde(default)]
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
}

enum McpClient {
    Stdio(RunningService<RoleClient, ()>),
    Http(http::Http),
}
impl McpServerConfig {
    pub fn validate(&self) -> Result<()> {
        if let Some(url) = &self.url {
            if url.len() > 4096
                || !self.command.is_empty()
                || !self.args.is_empty()
                || !self.env.is_empty()
            {
                return Err(SdkError::new("Supply either a URL or a stdio command"));
            }
            crate::providers::validated_endpoint(url)?;
        } else if !crate::tools::supports_shell() {
            return Err(SdkError::new(
                "Native Android supports HTTP MCP servers only",
            ));
        } else if self.command.trim().is_empty()
            || self.command.len() > 4096
            || self.command.chars().any(char::is_control)
            || self.args.len() > 128
            || self
                .args
                .iter()
                .any(|s| s.len() > 16384 || s.chars().any(char::is_control))
            || self.env.len() > 128
            || self.env.iter().any(|(k, v)| {
                k.len() + v.len() > 16384
                    || k.is_empty()
                    || k.contains('=')
                    || k.chars().chain(v.chars()).any(char::is_control)
            })
        {
            return Err(SdkError::new("Invalid command or MCP configuration size"));
        }
        Ok(())
    }
}
#[derive(Default)]
pub struct McpManager {
    clients: Mutex<HashMap<String, Arc<Mutex<McpClient>>>>,
}

#[allow(non_camel_case_types)]
pub type MCPManager = McpManager;

impl McpManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn connect_server(
        &self,
        name: impl Into<String>,
        config: McpServerConfig,
        context: Option<&ToolContext>,
    ) -> Result<()> {
        if !context.is_some_and(|context| context.allow_mcp_calls) {
            return Err(SdkError::new(
                "MCP server connections require explicit caller approval.",
            ));
        }
        let context = context.expect("approval check guarantees a context");
        config.validate()?;
        let name = name.into();
        if self.clients.lock().await.contains_key(&name) {
            return Ok(());
        }
        let timeout = context
            .timeout
            .unwrap_or(MCP_OPERATION_TIMEOUT)
            .min(MAX_MCP_TIMEOUT);
        let connect = async {
            if let Some(url) = &config.url {
                let client = http::Http::open(crate::providers::validated_endpoint(url)?).await?;
                return Ok(McpClient::Http(client));
            }
            let mut command = Command::new(&config.command);
            command.env_clear().kill_on_drop(true);
            for key in [
                "HOME",
                "PATH",
                "USERPROFILE",
                "SystemRoot",
                "TEMP",
                "TMP",
                "LANG",
                "PREFIX",
                "TMPDIR",
                "APPDATA",
                "LOCALAPPDATA",
            ] {
                if let Some(v) = std::env::var_os(key) {
                    command.env(key, v);
                }
            }
            if let Some(cwd) = &context.cwd {
                command.current_dir(cwd);
            }
            command.args(&config.args).envs(config.env.iter());
            let transport = TokioChildProcess::new(command)
                .map_err(|_| SdkError::new(format!("Could not launch MCP server {name}")))?;
            ().serve(transport)
                .await
                .map(McpClient::Stdio)
                .map_err(|_| SdkError::new(format!("MCP handshake failed on {name}")))
        };
        let client = tokio::select! {
            _=context.cancellation.cancelled()=>return Err(SdkError::new("MCP connection cancelled")),
            result=tokio::time::timeout(timeout,connect)=>result.map_err(|_|SdkError::new(format!("MCP server {name} timed out")))??,
        };
        self.clients
            .lock()
            .await
            .insert(name, Arc::new(Mutex::new(client)));
        Ok(())
    }

    pub async fn server_info(&self, name: &str) -> Option<Value> {
        let client = self.clients.lock().await.get(name).cloned()?;
        match &*client.lock().await {
            McpClient::Http(h) => Some(h.info.clone()),
            McpClient::Stdio(c) => c
                .peer_info()
                .and_then(|v| serde_json::to_value(&v.server_info).ok()),
        }
    }
    pub async fn list_tools(&self, name: &str, timeout: Duration) -> Result<Vec<Value>> {
        let client = self
            .clients
            .lock()
            .await
            .get(name)
            .cloned()
            .ok_or_else(|| SdkError::new("MCP server is offline"))?;
        let list = async {
            let mut result = match &mut *client.lock().await {
                McpClient::Http(h) => h.list().await?,
                McpClient::Stdio(c) => {
                    let tools = c
                        .list_all_tools()
                        .await
                        .map_err(|_| SdkError::new("MCP tool discovery failed"))?;
                    if tools.len() > MAX_MCP_TOOLS {
                        return Err(SdkError::new("MCP catalog exceeds tool limit"));
                    }
                    validate_json_size(&tools, MAX_MCP_TOOL_LIST_BYTES, "MCP tool list")?;
                    tools
                        .into_iter()
                        .map(serde_json::to_value)
                        .collect::<std::result::Result<Vec<Value>, _>>()?
                }
            };
            for tool in &mut result {
                if !tool["name"].as_str().is_some_and(|s| {
                    !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
                }) || !tool["inputSchema"].is_object()
                {
                    return Err(SdkError::new("Malformed tool descriptor"));
                }
                tool["server"] = Value::String(name.to_owned());
            }
            Ok(result)
        };
        tokio::time::timeout(timeout.min(MAX_MCP_TIMEOUT), list)
            .await
            .map_err(|_| SdkError::new("MCP tool discovery timed out"))?
    }
    pub async fn get_tools(&self) -> Vec<Value> {
        let mut names = self
            .clients
            .lock()
            .await
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        names.sort();
        let mut tools = vec![];
        let mut remaining = MAX_MCP_TOOL_LIST_BYTES;
        for name in names {
            if let Ok(items) = self.list_tools(&name, MCP_OPERATION_TIMEOUT).await {
                for item in items {
                    if tools.len() >= MAX_MCP_TOOLS {
                        return tools;
                    }
                    let Ok(n) = validate_json_size(&item, remaining, "MCP tool list") else {
                        return tools;
                    };
                    remaining -= n;
                    tools.push(item)
                }
            }
        }
        tools
    }

    pub async fn call_tool(
        &self,
        server_name: &str,
        tool_name: &str,
        args: Value,
        context: Option<&ToolContext>,
    ) -> Result<Value> {
        if !context.is_some_and(|context| context.allow_mcp_calls) {
            return Err(SdkError::new(
                "MCP tool calls require explicit caller approval.",
            ));
        }
        let context = context.expect("approval check guarantees a context");
        let client = self
            .clients
            .lock()
            .await
            .get(server_name)
            .cloned()
            .ok_or_else(|| SdkError::new(format!("MCP server {server_name} not connected")))?;
        if !args.is_object() {
            return Err(SdkError::new("MCP arguments must be an object"));
        }
        validate_json_size(&args, MAX_MCP_RESULT_BYTES, "MCP arguments")?;
        let timeout = context
            .timeout
            .unwrap_or(MCP_OPERATION_TIMEOUT)
            .min(MAX_MCP_TIMEOUT);
        let call = async {
            match &mut *client.lock().await {
                McpClient::Http(h) => h.call(tool_name, args).await,
                McpClient::Stdio(c) => {
                    let arguments: Map<String, Value> =
                        args.as_object().cloned().unwrap_or_default();
                    let params =
                        CallToolRequestParams::new(tool_name.to_owned()).with_arguments(arguments);
                    let value = c
                        .call_tool(params)
                        .await
                        .map_err(|_| SdkError::new("MCP tool call failed"))?;
                    validate_json_size(&value, MAX_MCP_RESULT_BYTES, "MCP tool result")?;
                    Ok(serde_json::to_value(value)?)
                }
            }
        };
        let result = tokio::select! {
            _=context.cancellation.cancelled()=>return Err(SdkError::new("MCP call cancelled")),
            result=tokio::time::timeout(timeout,call)=>result.map_err(|_|SdkError::new("MCP tool call timed out"))??,
        };
        validate_json_size(&result, MAX_MCP_RESULT_BYTES, "MCP tool result")?;
        Ok(result)
    }

    pub async fn disconnect_server(&self, name: &str) {
        let client = self.clients.lock().await.remove(name);
        if let Some(client) = client {
            let _ = tokio::time::timeout(Duration::from_secs(1), async {
                match &mut *client.lock().await {
                    McpClient::Stdio(c) => {
                        let _ = c.close().await;
                    }
                    McpClient::Http(c) => c.close().await,
                }
            })
            .await;
        }
    }
    pub async fn disconnect_all(&self) -> Result<()> {
        let clients = std::mem::take(&mut *self.clients.lock().await);
        let closes = clients.into_values().map(|client| async move {
            match &mut *client.lock().await {
                McpClient::Http(h) => h.close().await,
                McpClient::Stdio(c) => {
                    let _ = c.close().await;
                }
            }
        });
        tokio::time::timeout(
            Duration::from_secs(2),
            futures_util::future::join_all(closes),
        )
        .await
        .map_err(|_| SdkError::new("MCP disconnect timed out"))?;
        Ok(())
    }
}

pub fn mcp_manager() -> &'static McpManager {
    static MANAGER: OnceLock<McpManager> = OnceLock::new();
    MANAGER.get_or_init(McpManager::new)
}

#[allow(non_snake_case)]
pub fn mcpManager() -> &'static McpManager {
    mcp_manager()
}
