//! Only the provider's decisions are scripted. The real agent, access checks,
//! SDK tools, compiler and generated program must agree before reporting success.
use super::{
    ChatEvent, drive_turn,
    tests::{call, reply, request},
};
use serde_json::{Value, json};
use std::{fs, path::PathBuf, process::Command, time::Duration};
use tokio::sync::mpsc;

const MAIN: &str = r#"fn main() {
    let values = std::env::args().skip(1).map(|s| s.parse::<i32>().expect("integer"));
    println!("total={}", values.product::<i32>());
}
"#;
const MANIFEST: &str = "[package]\nname = \"total\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";
#[cfg(unix)]
const RUN: &str = "rustc --edition=2021 src/main.rs -o total && ./total 7 11";
#[cfg(windows)]
const RUN: &str = "rustc --edition=2021 src/main.rs -o total.exe && .\\total.exe 7 11";

struct Project(PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tool_result<'a>(history: &'a [Value], id: &str) -> &'a str {
    let result = history.last().unwrap();
    assert_eq!(result["role"], "tool");
    assert_eq!(result["tool_call_id"], id);
    assert_eq!(history[history.len() - 2]["tool_calls"][0]["id"], id);
    result["content"].as_str().unwrap()
}

#[tokio::test]
async fn build_a_project_repair_wrong_output_and_respect_denial() {
    for approved in [false, true] {
        let path = std::env::temp_dir().join(format!(
            "exoflow-cli-{}",
            super::super::session::create_id()
        ));
        fs::create_dir(&path).unwrap();
        let project = Project(path);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let req = request(
            project.0.clone(),
            "Create a Rust CLI project that adds signed integers. Build and run it, then correct any errors.".into(),
            tx,
        );
        let mut turns = 0;
        let provider = |_,
                        history: Vec<Value>,
                        _,
                        tools: Vec<Value>,
                        _|
         -> exoflow_sdk::GatewayStream {
            turns += 1;
            let call = |id: &str, name: &str, input: Value| {
                let public = format!("{name}-exocore");
                assert!(tools.iter().any(|t| t["function"]["name"] == public));
                assert!(!tools.iter().any(|t| t["function"]["name"] == name));
                call(id, &public, input)
            };
            let events = match turns {
                1 => call(
                    "main",
                    "write",
                    json!({"filePath":"src/main.rs", "content": MAIN}),
                ),
                2 if !approved => {
                    assert!(tool_result(&history, "main").contains("denied"));
                    reply("Permission denied. No project was created.")
                }
                2 => {
                    assert!(tool_result(&history, "main").contains("Completed"));
                    call(
                        "manifest",
                        "create",
                        json!({"filePath":"Cargo.toml", "content": MANIFEST}),
                    )
                }
                3 => {
                    assert!(tool_result(&history, "manifest").contains("Completed"));
                    call("trial", "shell", json!({"command":RUN}))
                }
                4 => {
                    // A zero exit status alone does not prove that the CLI adds.
                    let result = tool_result(&history, "trial");
                    assert!(
                        result.contains("exit 0") && result.contains("total=77"),
                        "{result}"
                    );
                    call("inspect", "read", json!({"filePath":"src/main.rs"}))
                }
                5 => {
                    assert!(tool_result(&history, "inspect").contains("values.product"));
                    call(
                        "repair",
                        "edit",
                        json!({
                            "filePath":"src/main.rs", "oldText":"values.product", "newText":"values.sum"
                        }),
                    )
                }
                6 => {
                    assert!(tool_result(&history, "repair").contains("Completed"));
                    call("verify", "shell", json!({"command":RUN}))
                }
                7 => {
                    let result = tool_result(&history, "verify");
                    assert!(
                        result.contains("exit 0") && result.contains("total=18"),
                        "{result}"
                    );
                    reply("Built the CLI and verified that 7 + 11 gives 18.")
                }
                _ => panic!("agent did not stop after its final answer"),
            };
            Box::pin(futures_util::stream::iter(events.into_iter().map(Ok)))
        };
        let listen = async {
            let mut permissions = 0;
            let mut started = std::collections::BTreeSet::new();
            let mut finished = std::collections::BTreeSet::new();
            let mut last = Vec::new();
            loop {
                match rx.recv().await.expect("agent exited without Finished") {
                    ChatEvent::Permission { input, reply, .. } => {
                        if permissions == 0 {
                            assert_eq!(input["filePath"], "src/main.rs");
                            assert_eq!(input["content"], MAIN);
                        } else {
                            assert!(approved);
                            assert_eq!(input["command"], RUN);
                        }
                        permissions += 1;
                        reply.send(approved).unwrap();
                    }
                    ChatEvent::ToolStarted {
                        id, name, command, ..
                    } => {
                        assert!(started.insert(id));
                        if name == "shell" {
                            assert_eq!(command.as_deref(), Some(RUN));
                        }
                    }
                    ChatEvent::Chunk(chunk, _) => {
                        if let ChatEvent::ShellOutput(id, _) = *chunk {
                            assert!(started.contains(&id) && !finished.contains(&id));
                        }
                    }
                    ChatEvent::ToolOutput { id, failed, .. } => {
                        assert!(finished.insert(id));
                        assert_eq!(started.contains(&id), approved);
                        assert_eq!(failed, !approved);
                    }
                    ChatEvent::History(history) => last = history,
                    ChatEvent::Error(e) => panic!("{e}"),
                    ChatEvent::Finished => break,
                    _ => {}
                }
            }
            assert_eq!(permissions, if approved { 3 } else { 1 });
            assert_eq!(started.len(), if approved { 6 } else { 0 });
            assert_eq!(finished.len(), if approved { 6 } else { 1 });
            let final_reply = last.last().unwrap();
            assert_eq!(final_reply["role"], "assistant");
            assert!(
                final_reply["content"]
                    .as_str()
                    .unwrap()
                    .contains(if approved { "18" } else { "denied" })
            );
        };
        tokio::time::timeout(Duration::from_secs(60), async {
            tokio::join!(drive_turn(req, provider), listen);
        })
        .await
        .expect("agent stopped responding");
        assert_eq!(turns, if approved { 7 } else { 2 });
        if !approved {
            assert!(fs::read_dir(&project.0).unwrap().next().is_none());
            continue;
        }
        assert_eq!(
            fs::read_to_string(project.0.join("Cargo.toml")).unwrap(),
            MANIFEST
        );
        assert_eq!(
            fs::read_to_string(project.0.join("src/main.rs")).unwrap(),
            MAIN.replace("values.product", "values.sum")
        );
        // Check different inputs independently of the provider's transcript.
        let output = Command::new(
            project
                .0
                .join(format!("total{}", std::env::consts::EXE_SUFFIX)),
        )
        .current_dir(&project.0)
        .args(["10", "-4", "3"])
        .output()
        .unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), "total=9");
    }
}

#[tokio::test]
async fn invalid_call_is_repaired_and_a_legacy_tree_gets_a_real_result() {
    let project = Project(std::env::temp_dir().join(super::super::session::create_id()));
    fs::create_dir(&project.0).unwrap();
    fs::write(project.0.join("PROJECT.md"), "local evidence").unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let req = request(
        project.0.clone(),
        "Show me the project structure.".into(),
        tx,
    );
    let mut turns = 0;
    let intro = "Let me start by showing you what's in the workspace:";
    let provider = |_, history: Vec<Value>, prompt: Value, _, _| -> exoflow_sdk::GatewayStream {
        turns += 1;
        let mut events = reply(&format!("{intro}\n\n"));
        match turns {
            1 => events.push(json!({"type":"message_delta","finish_reason":"invalid_tool_call"})),
            2 => {
                assert!(prompt.as_str().unwrap().contains("previous response"));
                assert_eq!(history.len(), 1);
                events.extend(call("inspect", "tree", json!({"path":".","depth":2})));
            }
            3 => {
                assert!(tool_result(&history, "inspect").contains("PROJECT.md"));
                assert_eq!(
                    history[1]["tool_calls"][0]["function"]["name"],
                    "tree-exocore"
                );
                assert_eq!(history[1]["content"], intro);
                events = reply("This directory contains PROJECT.md.");
            }
            _ => panic!("the agent should have stopped"),
        }
        Box::pin(futures_util::stream::iter(events.into_iter().map(Ok)))
    };
    let watch = async {
        let mut actions = 0;
        let mut notices = 0;
        let mut last = vec![];
        while let Some(event) = rx.recv().await {
            match event {
                ChatEvent::Permission { .. } => panic!("unexpected permission request"),
                ChatEvent::ToolOutput {
                    name,
                    content,
                    failed,
                    ..
                } => {
                    assert_eq!(name, "tree");
                    assert!(!failed && content.contains("PROJECT.md"));
                    actions += 1;
                }
                ChatEvent::Narrative(text) if text == intro => notices += 1,
                ChatEvent::History(history) => last = history,
                ChatEvent::Error(e) => panic!("{e}"),
                ChatEvent::Finished => break,
                _ => {}
            }
        }
        assert_eq!(actions, 1);
        assert_eq!(last.len(), 4);
        assert_eq!(last[3]["content"], "This directory contains PROJECT.md.");
        assert_eq!(notices, 1);
        assert_eq!(last[1]["content"], intro);
        assert_eq!(last.iter().filter(|m| m["content"] == intro).count(), 1);
    };
    tokio::join!(drive_turn(req, provider), watch);
    assert_eq!(turns, 3);
}
