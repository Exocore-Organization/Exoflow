//! A separate text-only conversation with no tools and no access to the main history.
use super::*;
use exoflow_sdk::{
    GatewayOptions, GatewayStream,
    usage::{Meter, Usage},
};
use futures_util::StreamExt;

#[derive(Default)]
pub(super) struct Side {
    history: Vec<Value>,
    model: String,
    pending: Option<(String, CancellationToken)>,
    pub usage: Usage,
    notice: String,
}
impl Drop for Side {
    fn drop(&mut self) {
        if let Some((_, token)) = &self.pending {
            token.cancel()
        }
    }
}
impl Side {
    pub fn active(&self) -> bool {
        self.pending.is_some()
    }
    fn lines(&self) -> Vec<String> {
        let mut lines = vec![];
        for v in &self.history {
            let label = if v["role"] == "user" {
                "You"
            } else {
                "ExoFlow"
            };
            lines.push(format!("─ {label}"));
            lines.extend(
                v["content"]
                    .as_str()
                    .unwrap_or("")
                    .lines()
                    .map(str::to_owned),
            );
        }
        if let Some((question, _)) = &self.pending {
            lines.push(format!("You · {question}"));
            lines.push("Waiting for model…".into());
        }
        if !self.notice.is_empty() {
            lines.push(self.notice.clone())
        }
        if lines.is_empty() {
            lines.push("Use /btw QUESTION to start a separate chat.".into());
        }
        lines
    }
}
pub(super) fn options(settings: &Value, signal: CancellationToken) -> GatewayOptions {
    let get = |key: &str| {
        settings[key]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    GatewayOptions {
        signal,
        exocore_api_key: get("exocoreApiKey"),
        max_tokens: Some(2048),
        ..Default::default()
    }
}
pub(super) async fn collect(
    mut stream: GatewayStream,
    mut meter: Meter,
    signal: CancellationToken,
) -> Result<(String, Usage), String> {
    let mut text = String::new();
    loop {
        let item = tokio::select! {
            biased;
            _=signal.cancelled()=>return Err("Cancelled".into()),
            item=stream.next()=>item,
        };
        let Some(item) = item else { break };
        let e = item.map_err(|e| e.to_string())?;
        if e["content_block"]["type"] == "tool_use" {
            return Err("Tools are disabled in this conversation.".into());
        }
        meter.observe(&e);
        if e["delta"]["type"] == "text_delta"
            && let Some(delta) = e["delta"]["text"].as_str()
        {
            if text.len() + delta.len() > 64 * 1024 {
                return Err("Response exceeds 64 KiB.".into());
            }
            text.push_str(delta);
        }
    }
    let clean = logger::strip_terminal_sequences(&crate::parser::extract_messages(&text));
    if clean.trim().is_empty() {
        return Err("Empty text response".into());
    }
    Ok((clean, meter.finish()))
}
impl App {
    pub(super) fn side_command(&mut self, query: &str) {
        if query == "stop" {
            if let Some((_, token)) = &self.side.pending {
                token.cancel()
            }
            return;
        }
        if query == "clear" {
            if self.side.active() {
                self.push_error("Use /btw stop before clearing an active question.".into());
                return;
            }
            self.side = Side::default();
            self.status = "Side conversation cleared".into();
            return;
        }
        if !query.is_empty() {
            if self.side.active() {
                self.push_error(
                    "A side response is still pending. Use /btw stop to cancel it.".into(),
                );
                return;
            }
            if self.model.is_empty() {
                self.push_error("Choose a model with /models.".into());
                return;
            }
            if query.len() > 8192 {
                self.push_error("Keep side questions within 8 KiB.".into());
                return;
            }
            if self.side.model != self.model {
                self.side = Side::default();
                self.side.model = self.model.clone();
            }
            let cancel = CancellationToken::new();
            self.side.notice.clear();
            self.side.pending = Some((query.into(), cancel.clone()));
            let mut history = self.side.history.clone();
            history.push(json!({"role":"user","content":query}));
            let model = self.model.clone();
            let mut opts = options(&self.settings, cancel.clone());
            let settings = self.request_settings();
            let tx = self.events_tx.clone();
            tokio::spawn(async move {
                let mut system = "Answer this independent side question directly. You have no tools. Do not claim to have inspected the project or modified anything.".to_owned();
                opts.reasoning_effort = super::effort::apply(&model, &settings, &mut system);
                let meter = Meter::new(&system, &history, &[]);
                let stream = exoflow_sdk::chat_stream(model, history, json!(system), vec![], opts);
                let result = collect(stream, meter, cancel).await;
                let _ = tx.send(ChatEvent::Side(result));
            });
        }
        self.show_side()
    }
    fn show_side(&mut self) {
        let rows = self.side.lines();
        let end = rows.len().saturating_sub(1);
        self.open_picker(
            PickerKind::Side,
            format!(
                "Side chat · {} tokens · Esc returns",
                self.side.usage.label()
            ),
            rows,
            false,
        );
        if let Some(p) = &mut self.picker {
            p.selected = end
        }
    }
    pub(super) fn side_result(&mut self, result: Result<(String, Usage), String>) {
        let Some((q, _)) = self.side.pending.take() else {
            return;
        };
        match result {
            Ok((text, usage)) => {
                self.side.history.push(json!({"role":"user","content":q}));
                self.side
                    .history
                    .push(json!({"role":"assistant","content":text}));
                self.side.usage.accumulate(usage);
                self.session_usage.accumulate(usage);
                while self.side.history.len() > 2
                    && (self.side.history.len() > 16
                        || exoflow_sdk::usage::json_bytes(&self.side.history) > 48 * 1024)
                {
                    self.side.history.drain(..2);
                }
            }
            Err(e) => self.side.notice = format!("Side chat · {e}"),
        }
        if self
            .picker
            .as_ref()
            .is_some_and(|p| p.kind == PickerKind::Side)
        {
            self.show_side()
        } else if !self.is_loading {
            self.status = "Side response ready · /btw".into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn independent_text_and_no_tools() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        app.history = vec![json!({"role":"user","content":"main goal"})];
        let before = app.history.clone();
        let token = CancellationToken::new();
        app.side.pending = Some(("other".into(), token.clone()));
        app.submit("/btw".into());
        let stream = futures_util::stream::iter([
            Ok(json!({"delta":{"type":"text_delta","text":"two"}})),
            Ok(json!({"usage":{"total_tokens":17}})),
        ]);
        app.side_result(collect(Box::pin(stream), Meter::default(), token.clone()).await);
        assert_eq!(app.side.history[1]["content"], "two");
        assert_eq!(app.session_usage.total, 17);
        assert_eq!(app.usage.total, 0);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.picker.is_none());
        assert_eq!(before, app.history);
        let stream = futures_util::stream::iter([Ok(json!({"content_block":{"type":"tool_use"}}))]);
        assert!(
            collect(Box::pin(stream), Meter::default(), token)
                .await
                .is_err()
        );
    }
}
