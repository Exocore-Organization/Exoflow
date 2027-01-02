//! Exercise the guest's private stdin bootstrap using the real TUI.
//! A wrapper can launch under PRoot or QEMU and must preserve stdin and HOME.
use exoflow_link::{ADDR, Channel, MAX_STATE, Secret};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    net::TcpListener,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

struct Host(Child, PathBuf);
impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        let _ = fs::remove_dir_all(&self.1);
    }
}
fn request(client: &mut Channel, msg: Value) -> Value {
    client.send(&serde_json::to_vec(&msg).unwrap()).unwrap();
    client.receive(MAX_STATE).unwrap()
}
#[test]
#[ignore = "requires isolated port 3210 and EXOFLOW_TEST_TUI"]
fn guest_round_trip() {
    drop(TcpListener::bind(ADDR).expect("Port 3210 is busy"));
    let bin = std::env::var_os("EXOFLOW_TEST_TUI").expect("Set a TUI executable path");
    let home = std::env::temp_dir().join(format!("exoflow-guest-{}", std::process::id()));
    fs::create_dir(&home).unwrap();
    let workspace = home.join("workspace");
    fs::create_dir(&workspace).unwrap();
    let sessions = home.join("exocore/exoflow/sessions");
    fs::create_dir_all(&sessions).unwrap();
    for id in ["history-one", "history-two"] {
        let saved = json!({
            "schema_version":1, "id":id,"title":"Original", "model":"chatgpt-free",
            "cwd":workspace, "updated_at":"00000000001798765432",
            "messages":[{"role":"user","content":"Retain this turn"}]
        });
        fs::write(
            sessions.join(format!("{id}.json")),
            serde_json::to_vec(&saved).unwrap(),
        )
        .unwrap();
    }
    let key = Secret::generate().unwrap();
    let mut child = Command::new(bin)
        .arg("--allow-remote")
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("HOME", &home)
        .env("EXOFLOW_BOOTSTRAP_STDIN", "1")
        .current_dir(&workspace)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{}", key.hex()).unwrap();
    let mut host = Host(child, home);
    let started = Instant::now();
    let mut client = loop {
        assert!(
            host.0.try_wait().unwrap().is_none(),
            "TUI exited during startup"
        );
        if let Ok(c) = Channel::connect(&key) {
            break c;
        }
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "TUI startup timeout"
        );
        thread::sleep(Duration::from_millis(50));
    };
    assert!(Channel::connect(&Secret::generate().unwrap()).is_err());
    let initial = request(&mut client, json!({"op":"state"}));
    assert_eq!(initial["state"]["username"], "");
    assert_eq!(initial["state"]["version"], 1);
    assert_eq!(
        request(
            &mut client,
            json!({"op":"prompt","text":"unsafe before onboarding"})
        )["ok"],
        false
    );
    let user = request(&mut client, json!({"op":"username","text":"Local QA"}));
    assert_eq!(user["state"]["username"], "Local QA");
    assert_eq!(user["state"]["thinking"], true);
    let mode = request(&mut client, json!({"op":"prompt","text":"/thinking off"}));
    assert_eq!(mode["ok"], true);
    assert_eq!(mode["state"]["thinking"], true);
    let invalid = request(&mut client, json!({"op":"workspace","path":".."}));
    assert_eq!(invalid["ok"], false);
    let next = request(&mut client, json!({"op":"prompt","text":"/help"}));
    assert_eq!(next["ok"], true);
    if !next["state"]["picker"].is_null() {
        let id = &next["state"]["picker"]["id"];
        assert_eq!(
            request(&mut client, json!({"op":"close","id":-1}))["ok"],
            false
        );
        assert_eq!(
            request(&mut client, json!({"op":"close","id":id}))["ok"],
            true
        );
    }
    // Keep the first connection idle while the second requests shutdown.
    let mut other = Channel::connect(&key).unwrap();
    let session = request(&mut other, json!({"op":"state"}));
    assert_eq!(session["state"]["session"], user["state"]["session"]);
    assert_eq!(request(&mut other, json!({"op":"new"}))["ok"], true);
    if std::env::var_os("EXOFLOW_TEST_LIVE_READ").is_some() {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes).unwrap();
        let evidence = hex::encode(bytes);
        fs::write(workspace.join("sample.txt"), &evidence).unwrap();
        let mode = request(&mut other, json!({"op":"mode","plan":true}));
        assert_eq!(mode["state"]["plan"], true);
        let submitted = request(
            &mut other,
            json!({"op":"prompt","text":"Use the read-exocore tool once to read sample.txt from this workspace. Reply with its exact content only. Do not use other tools."}),
        );
        assert_eq!(submitted["ok"], true);
        let deadline = Instant::now() + Duration::from_secs(90);
        loop {
            assert!(Instant::now() < deadline, "Live file read timed out");
            thread::sleep(Duration::from_millis(400));
            let data = request(&mut other, json!({"op":"state"}));
            let state = &data["state"];
            assert!(
                state["permission"].is_null(),
                "Live test never grants permissions"
            );
            if state["running"] == true || state["queued"].as_u64().unwrap_or_default() > 0 {
                continue;
            }
            let rows = state["messages"].as_array().unwrap();
            let matches = |v: &Value| v["text"].as_str().is_some_and(|t| t.contains(&evidence));
            let read_count = rows
                .iter()
                .filter_map(|row| row["calls"].as_array())
                .flatten()
                .filter(|call| matches(call) && call["failed"] == false)
                .count();
            let tool = rows.iter().position(|m| m["role"] == "tool").unwrap();
            let finished_phase =
                |m: &Value| m["role"] == "thinking" && m["running"] == false && m["ms"].is_number();
            assert!(rows[..tool].iter().any(finished_phase));
            assert!(rows[tool + 1..].iter().any(finished_phase));
            assert_eq!(read_count, 1, "Expected exactly one verified tool result");
            assert!(
                rows.iter()
                    .any(|row| row["role"] == "assistant" && matches(row)),
                "Missing verified model reply"
            );
            break;
        }
    }
    history_round_trip(&mut other, &sessions);
    assert_eq!(request(&mut other, json!({"op":"stop"}))["stopped"], true);
    drop(other);
    let finish = Instant::now();
    while host.0.try_wait().unwrap().is_none() {
        assert!(
            finish.elapsed() < Duration::from_secs(8),
            "TUI did not exit"
        );
        thread::sleep(Duration::from_millis(30));
    }
    assert!(host.0.wait().unwrap().success());
    assert!(client.receive(MAX_STATE).is_err());
}

fn history_round_trip(client: &mut Channel, sessions: &std::path::Path) {
    let open = json!({"op":"session","id":"history-one"});
    assert_eq!(
        request(client, open.clone())["state"]["session"],
        "history-one"
    );
    for session in ["history-two", "history-one"] {
        let rejected = request(
            client,
            json!({"op":"edit_prompt","session":session,"message":999999,"text":"Wrong turn"}),
        );
        assert_eq!(rejected["ok"], false);
        if session == "history-two" {
            assert_eq!(
                rejected["error"],
                "Conversation changed. Review the message again."
            );
        }
    }
    let unchanged = request(client, json!({"op":"state"}));
    assert_eq!(unchanged["state"]["session"], "history-one");
    assert_eq!(
        unchanged["state"]["messages"][0]["text"],
        "Retain this turn"
    );
    let rename = request(
        client,
        json!({"op":"history","ids":["history-one"],"action":"rename","text":"Renamed"}),
    );
    assert_eq!(rename["state"]["title"], "Renamed");
    let both = ["history-one", "history-two"];
    let archive = request(
        client,
        json!({"op":"history","ids":both,"action":"archive"}),
    );
    assert_eq!(archive["ok"], true);
    assert_ne!(archive["state"]["session"], "history-one");
    assert_eq!(
        archive["state"]["archivedSessions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(request(client, open.clone())["ok"], false);
    let restored = request(
        client,
        json!({"op":"history","ids":both,"action":"restore"}),
    );
    assert_eq!(restored["state"]["archivedSessions"], json!([]));
    let resumed = request(client, open);
    assert_eq!(resumed["state"]["title"], "Renamed");
    assert!(
        resumed["state"]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["text"] == "Retain this turn")
    );
    let mut delete = json!({"op":"history","ids":both,"action":"delete"});
    assert_eq!(request(client, delete.clone())["ok"], false);
    assert!(sessions.join("history-one.json").is_file());
    delete["confirmed"] = json!(true);
    assert_eq!(request(client, delete)["ok"], true);
    for id in both {
        for ext in ["json", "bak"] {
            assert!(!sessions.join(format!("{id}.{ext}")).exists());
        }
    }
}
