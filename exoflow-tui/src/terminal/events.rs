use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;
use tokio::sync::{mpsc, oneshot};

pub enum ChatEvent {
    Chunk(Box<ChatEvent>, tokio::sync::SemaphorePermit<'static>),
    Goal(super::goal::Goal),
    Side(Result<(String, exoflow_sdk::usage::Usage), String>),
    Worker(usize, super::agents::Update),
    TakeFollowup(oneshot::Sender<Option<String>>),
    ManageJob {
        action: exoflow_sdk::tools::JobAction,
        mode: super::access::Mode,
        cancellation: tokio_util::sync::CancellationToken,
        reply: oneshot::Sender<Result<String, String>>,
    },
    JobOutput(u64, String),
    JobDone(u64, Result<exoflow_sdk::tools::ToolReport, String>),
    PluginChecked(String, Result<Vec<String>, String>),
    Discovered(Option<super::exo_login::Discovery>),
    ModelWindow(Box<exoflow_sdk::providers::Provider>, usize),
    ExoLogin(exoflow_sdk::providers::exollmai::LoginRequest),
    ProviderChecked(Result<String, String>),
    Changes(Vec<String>),
    ModelStart(std::time::Instant),
    ModelEnd {
        elapsed: std::time::Duration,
        signaled: bool,
        summary: String,
        outcome: &'static str,
    },
    Status(String),
    Info(String),
    Compacted(super::context::Report),
    Narrative(String),
    Text(String),
    ClearStream,
    ToolStarted {
        id: u64,
        name: String,
        command: Option<String>,
        path: Option<String>,
        shell_input: Option<mpsc::Sender<String>>,
    },
    ToolOutput {
        id: u64,
        name: String,
        content: String,
        failed: bool,
    },
    AgentBoard {
        run_id: usize,
        content: String,
    },
    OutputCard {
        name: String,
        content: String,
        language: Option<String>,
        path: Option<String>,
    },
    Permission {
        name: String,
        input: Value,
        reply: oneshot::Sender<bool>,
    },
    Question {
        question: exoflow_sdk::questions::Question,
        step: (usize, usize),
        reply: oneshot::Sender<Value>,
    },
    ShellOutput(u64, String),
    ShellInputClosed,
    ShellSensitive(bool),

    Usage(exoflow_sdk::usage::Usage),
    Checkpoint(Vec<Value>, oneshot::Sender<Result<String, String>>),
    History(Vec<Value>),
    Finished,
    Error(String),
}

pub type EventSender = mpsc::UnboundedSender<ChatEvent>;

// Independent of provider call IDs, which can be missing or reused by
// another worker or turn. Allocating a new ID per invocation also lets a
// late shell chunk be discarded without touching a newer identical call.
pub(super) fn tool_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Only expose display fields. Never serialize a raw provider argument map
/// into the transcript. Use the same interpretation for restored sessions.
pub(super) fn tool_target(name: &str, input: &Value) -> (Option<String>, Option<String>) {
    let local = exoflow_sdk::tools::local_name(name);
    let field = |key: &str| input[key].as_str().filter(|s| !s.is_empty());
    let command = match local {
        "cshell" if field("action") != Some("start") => {
            field("action").map(|action| match input["id"].as_u64() {
                Some(id) => format!("{action} #{id}"),
                None => action.into(),
            })
        }
        "shell" | "bash" | "cshell" => field("command").or_else(|| field("commandLine")).map(|s| {
            if super::shell_sensitive(s) {
                "[sensitive command]".into()
            } else {
                s.to_owned()
            }
        }),
        "grep" | "glob" => field("pattern").map(super::access::redact),
        "wikipedia" | "search" => field("query").map(super::access::redact),
        "memory" => field("action").map(super::access::redact),
        "fetch_site" | "fetch" => field("url")
            .and_then(|url| reqwest::Url::parse(url).ok())
            .and_then(|url| url.host_str().map(str::to_owned)),
        _ => None,
    };
    let path = field("filePath")
        .or_else(|| field("path"))
        .or_else(|| field("file_path"))
        .or_else(|| match local {
            "tree" => Some("."),
            "shell" | "bash" => field("cwd"),
            _ => None,
        })
        .map(super::access::redact);
    (command, path)
}

pub(super) fn rejected(sender: &EventSender, name: &str, content: &str) {
    let _ = sender.send(ChatEvent::ToolOutput {
        id: tool_id(),
        name: name.to_owned(),
        content: content.to_owned(),
        failed: true,
    });
}

/// One start and one terminal event, including when a worker future is
/// cancelled while waiting for another worker to release a write lock.
pub(super) struct Invocation<'a> {
    sender: &'a EventSender,
    pub id: u64,
    label: Option<String>,
}

impl<'a> Invocation<'a> {
    pub fn start(
        sender: &'a EventSender,
        label: &str,
        name: &str,
        input: &Value,
        shell_input: Option<mpsc::Sender<String>>,
    ) -> Self {
        let id = tool_id();
        let (command, path) = tool_target(name, input);
        let _ = sender.send(ChatEvent::ToolStarted {
            id,
            name: label.to_owned(),
            command,
            path,
            shell_input,
        });
        Self {
            sender,
            id,
            label: Some(label.to_owned()),
        }
    }

    pub fn finish(mut self, content: String, failed: bool) {
        if let Some(name) = self.label.take() {
            let _ = self.sender.send(ChatEvent::ToolOutput {
                id: self.id,
                name,
                content,
                failed,
            });
        }
    }
}

impl Drop for Invocation<'_> {
    fn drop(&mut self) {
        if let Some(name) = self.label.take() {
            let _ = self.sender.send(ChatEvent::ToolOutput {
                id: self.id,
                name,
                content: "Tool interrupted before completion.".into(),
                failed: true,
            });
        }
    }
}

// Bound the high-volume producers separately from control events. An approval,
// cancellation or end-of-stream can still be delivered with the data queue full.
static STREAM_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(96);
pub(super) async fn stream(tx: &EventSender, event: ChatEvent) {
    if let Ok(slot) = STREAM_SLOTS.acquire().await {
        let _ = tx.send(ChatEvent::Chunk(Box::new(event), slot));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn same_tool_can_finish_out_of_order_and_interruption_closes_once() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let first = Invocation::start(&tx, "shell", "shell", &json!({"command":"pwd"}), None);
        let second = Invocation::start(&tx, "shell", "shell", &json!({"command":"ls"}), None);
        let a = first.id;
        let b = second.id;
        assert_ne!(a, b);
        second.finish("done".into(), false);
        drop(first);
        for (expected, cmd) in [(a, "pwd"), (b, "ls")] {
            assert!(
                matches!(rx.try_recv(), Ok(ChatEvent::ToolStarted { id, command:Some(command), .. })
                if id == expected && command == cmd)
            );
        }
        for (expected, error) in [(b, false), (a, true)] {
            assert!(
                matches!(rx.try_recv(), Ok(ChatEvent::ToolOutput { id, failed, .. })
                if id == expected && failed == error)
            );
        }
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn targets_preserve_commands_and_never_use_raw_arguments_as_labels() {
        let command = format!("echo {}", "🦊".repeat(650));
        let shell = tool_target("shell-exocore", &json!({"command":command,"cwd":"src"}));
        assert_eq!(shell, (Some(command), Some("src".into())));
        let grep = tool_target("grep-exocore", &json!({"pattern":"feature", "path":"src"}));
        assert_eq!(grep, (Some("feature".into()), Some("src".into())));
        let web = tool_target(
            "fetch_site-exocore",
            &json!({"url":"https://user:private@example.org/path?token=fixture"}),
        );
        assert_eq!(web.0.as_deref(), Some("example.org"));
        assert_eq!(
            tool_target("shell", &json!({"command":"cli --token fixture"}))
                .0
                .as_deref(),
            Some("[sensitive command]")
        );
        assert_eq!(
            tool_target("mcp_custom", &json!({"payload":"private"})),
            (None, None)
        );
    }
    #[tokio::test]
    async fn producer_waits_and_control_still_works() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        for _ in 0..96 {
            stream(&tx, ChatEvent::Text("x".into())).await
        }
        assert!(
            tokio::time::timeout(
                std::time::Duration::from_millis(10),
                stream(&tx, ChatEvent::Text("y".into()))
            )
            .await
            .is_err()
        );
        tx.send(ChatEvent::Finished).unwrap();
        drop(rx.recv().await);
        stream(&tx, ChatEvent::Text("z".into())).await;
    }
}
