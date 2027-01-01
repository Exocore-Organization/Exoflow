//! Startup checks are finite, independent of normal model traffic, and opt-in per server.
use super::*;
use exoflow_sdk::{McpManager, ToolContext};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Health {
    pending: BTreeMap<String, bool>,
    results: BTreeMap<String, Result<Vec<String>, String>>,
    stop: CancellationToken,
}
impl Health {
    pub fn available(&self, name: &str) -> bool {
        !self.pending.contains_key(name)
            && self
                .results
                .get(name)
                .is_some_and(|v| v.as_ref().is_ok_and(|tools| !tools.is_empty()))
    }
    pub fn required(&self) -> bool {
        self.pending.values().any(|required| *required)
    }
    pub fn progress(&self) -> Option<String> {
        let name = self.pending.keys().next()?;
        Some(format!(
            "◌ Initializing plugins · {name} · {} remaining",
            self.pending.len()
        ))
    }
    pub fn summary(&self, name: &str) -> String {
        if self.pending.contains_key(name) {
            return "◌ checking".into();
        }
        match self.results.get(name) {
            Some(Ok(list)) => format!("✓ {} tools", list.len()),
            Some(Err(_)) => "! unavailable".into(),
            None => "unchecked".into(),
        }
    }
    pub fn shutdown(&self) {
        self.stop.cancel();
    }
}

// The local editor has a pinned loopback endpoint and a separate identity
// and tool check in discover(). A matching name alone never authorizes stdio.
pub(super) fn is_local_editor(name: &str, config: &McpServerConfig) -> bool {
    name == "exomotion"
        && config.url.as_deref() == Some(exoflow_sdk::mcp::exomotion::URL)
        && config.validate().is_ok()
}

pub(super) async fn discover(
    manager: &McpManager,
    name: &str,
    config: McpServerConfig,
    cwd: &std::path::Path,
    cancel: &CancellationToken,
) -> Result<Vec<Value>, String> {
    config.validate().map_err(|e| e.to_string())?;
    let editor = is_local_editor(name, &config);
    let timeout = if editor {
        Duration::from_millis(1600)
    } else {
        Duration::from_secs(4)
    };
    let ctx = ToolContext {
        cwd: Some(cwd.into()),
        timeout: Some(timeout),
        allow_mcp_calls: true,
        cancellation: cancel.clone(),
        ..Default::default()
    };
    let mut failure = String::new();
    for attempt in 0..if editor { 1 } else { 2 } {
        if attempt > 0 {
            tokio::select! {_=cancel.cancelled()=>return Err("Cancelled".into()),_=tokio::time::sleep(Duration::from_millis(400))=>{}}
        }
        let result = tokio::select! {
            _=cancel.cancelled()=>return Err("Cancelled".into()),
            value=tokio::time::timeout(timeout,async{
                manager.connect_server(name,config.clone(),Some(&ctx)).await?;
                manager.list_tools(name,timeout).await
            })=>value,
        };
        match result {
            Ok(Ok(tools)) => {
                if editor {
                    let info = manager.server_info(name).await.unwrap_or_default();
                    exoflow_sdk::mcp::exomotion::verify(&info, &tools)
                        .map_err(|e| e.to_string())?;
                }
                return Ok(tools);
            }
            Ok(Err(e)) => failure = e.to_string(),
            Err(_) => failure = "Timed out".into(),
        }
        manager.disconnect_server(name).await;
    }
    Err(failure)
}
impl App {
    pub(super) fn init_plugins(&mut self) {
        let mut servers = self.settings["mcpServers"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(name, v)| match v["startup"].as_str() {
                Some("required") => Some((name.clone(), true)),
                Some("optional") => Some((name.clone(), false)),
                _ => None,
            })
            .collect::<Vec<_>>();
        servers.sort_by_key(|(_, r)| !*r);
        if servers.len() > 8 {
            self.push_info("Startup checks limited to 8 plugins. Use /plugins retry NAME for additional servers.".into())
        }
        for (name, required) in servers.into_iter().take(8) {
            self.check_plugin(&name, required)
        }
    }
    pub(super) fn check_plugin(&mut self, name: &str, required: bool) {
        if self.plugin_health.pending.contains_key(name)
            || self.settings["disabledMcp"]
                .as_array()
                .is_some_and(|v| v.iter().any(|n| n == name))
        {
            return;
        }
        let Ok(cfg) =
            serde_json::from_value::<McpServerConfig>(self.settings["mcpServers"][name].clone())
        else {
            self.push_error(format!("Unknown MCP server {name}"));
            return;
        };
        if self.read_only() && cfg.url.is_none() {
            self.push_info(format!("Read-only mode skipped local process @{name}."));
            return;
        }
        let local_probe =
            self.settings["mcpServers"][name]["builtin"] == true && is_local_editor(name, &cfg);
        self.plugin_health.pending.insert(name.into(), required);
        let name = name.to_string();
        let tx = self.events_tx.clone();
        let cwd = self.cwd.clone();
        let stop = self.plugin_health.stop.child_token();
        tokio::spawn(async move {
            // A missing optional editor should not initialize the HTTP/TLS stack.
            if local_probe {
                let address = std::net::SocketAddr::from(([127, 0, 0, 1], 20343));
                let ready = tokio::select! {
                    _=stop.cancelled()=>return,
                    connection=tokio::time::timeout(Duration::from_millis(350),tokio::net::TcpStream::connect(address))=>matches!(connection,Ok(Ok(_))),
                };
                if !ready {
                    let _ = tx.send(ChatEvent::PluginChecked(
                        name,
                        Err("Local editor unavailable".into()),
                    ));
                    return;
                }
            }
            let manager = McpManager::new();
            let result = discover(&manager, &name, cfg, &cwd, &stop)
                .await
                .map(|tools| {
                    tools
                        .iter()
                        .filter_map(|v| v["name"].as_str().map(str::to_owned))
                        .collect()
                });
            let _ = tx.send(ChatEvent::PluginChecked(name, result));
            let _ = manager.disconnect_all().await;
        });
    }
    pub(super) fn plugin_result(&mut self, name: String, result: Result<Vec<String>, String>) {
        let probe = self.plugin_health.pending.remove(&name).is_some();
        let optional_editor =
            probe && name == "exomotion" && self.settings["mcpServers"][&name]["builtin"] == true;
        self.plugin_health.results.insert(name.clone(), result);
        if optional_editor && matches!(self.plugin_health.results.get(&name), Some(Err(_))) {
            return;
        }
        let summary = self.plugin_health.summary(&name);
        if let Some(Err(e)) = self.plugin_health.results.get(&name) {
            self.push_info(format!(
                "! @{name} unavailable · {e}. Check /plugins mcp or use /plugins retry {name}."
            ));
        } else {
            self.status = format!("{summary} · @{name}");
        }
    }
    pub(super) fn plugin_health_command(&mut self, op: &str, args: &str) {
        if op == "health" {
            let mut lines = vec![];
            if let Some(map) = self.settings["mcpServers"].as_object() {
                for name in map.keys() {
                    lines.push(format!("@{name} · {}", self.plugin_health.summary(name)))
                }
            }
            self.push_info(if lines.is_empty() {
                "No configured services".into()
            } else {
                lines.join("\n")
            });
            return;
        }
        let (name, policy) = args.split_once(' ').unwrap_or((args, ""));
        let Some(cfg) = self.settings["mcpServers"].get(name) else {
            self.push_error("Select an installed server from /plugins.".into());
            return;
        };
        if op == "tools" {
            let listing = self
                .plugin_health
                .results
                .get(name)
                .and_then(|r| r.as_ref().ok())
                .map(|tools| tools.join("\n"))
                .unwrap_or_else(|| format!("Use /plugins retry {name} to discover tools."));
            self.push_info(listing);
            return;
        }
        if op == "startup" && !matches!(policy, "required" | "optional" | "off") {
            self.push_error("Use /plugins startup NAME required|optional|off".into());
            return;
        }
        let source = cfg["url"]
            .as_str()
            .or_else(|| cfg["command"].as_str())
            .unwrap_or("unconfigured");
        self.confirm_plugin(plugins::Pending::Probe(
            name.into(),
            if op == "retry" {
                "once".into()
            } else {
                policy.into()
            },
            source.into(),
        ));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_connection_exemption_requires_the_exact_http_transport() {
        let url = exoflow_sdk::mcp::exomotion::URL;
        let local = serde_json::from_value(json!({"url":url})).unwrap();
        assert!(is_local_editor("exomotion", &local));
        assert!(!is_local_editor("other", &local));
        for cfg in [
            json!({"command":"editor"}),
            json!({"url":url,"command":"editor"}),
            json!({"url":"http://127.0.0.1:20344/mcp"}),
            json!({"url":"https://example.org/mcp","builtin":true}),
        ] {
            assert!(!is_local_editor(
                "exomotion",
                &serde_json::from_value(cfg).unwrap()
            ));
        }
    }

    #[test]
    fn gating_preserves_input_and_releases_after_failure() {
        let mut a = App::new("Ada".into(), None, None, false, false);
        a.plugin_health.pending.insert("test".into(), true);
        a.input = "draft".into();
        a.cursor = 5;
        a.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(a.input, "draft");
        a.plugin_result("test".into(), Err("offline".into()));
        assert!(!a.plugin_health.required() && !a.is_loading);
    }
    #[tokio::test]
    async fn canceled_startup_does_not_wait_for_process() {
        let token = CancellationToken::new();
        token.cancel();
        let cfg =
            serde_json::from_value(json!({"command":"missing-exoflow-test-command"})).unwrap();
        assert!(
            discover(
                &McpManager::new(),
                "test",
                cfg,
                std::path::Path::new("."),
                &token
            )
            .await
            .is_err()
        );
    }
}
