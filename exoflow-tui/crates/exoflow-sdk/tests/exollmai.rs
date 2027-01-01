//! Opt-in local integration. Only the fixture string can leave the test
//! workspace. No provider-generated path or other tool is ever executed.
use exoflow_sdk::{
    GatewayOptions, ToolContext, chat_stream, execute_tool_by_name, get_tool_definitions,
    providers::{self, exollmai},
};
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::{
    fs,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[tokio::test]
#[ignore = "requires EXOFLOW_TEST_EXOLLMAI_MODEL and a connected loopback profile"]
async fn local_exollmai_read_and_report() {
    let name =
        std::env::var("EXOFLOW_TEST_EXOLLMAI_MODEL").expect("choose a local ExoLlmAI test profile");
    let profile = providers::find(&name).expect("missing local ExoLlmAI test profile");
    assert_eq!(exollmai::base_url(&profile), Some(exollmai::LOCAL));
    let window = exollmai::discover_window(&profile)
        .await
        .or(profile.context);
    println!(
        "Advertised window {window:?}, native tools {}",
        profile.tools
    );
    let tools: Vec<_> = get_tool_definitions()
        .into_iter()
        .filter(|t| t["function"]["name"] == "read-exocore")
        .collect();
    assert_eq!(tools.len(), 1);
    let mut history = vec![
        json!({"role":"user","content":"Use read-exocore to read probe.txt. Answer with only the label inside it."}),
    ];
    let label = format!(
        "leaf-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    for turn in 0..2 {
        let mut events = chat_stream(
            name.clone(),
            history.clone(),
            json!(
                "Use the available read tool first. After the tool result, answer the user directly."
            ),
            tools.clone(),
            GatewayOptions {
                max_tokens: Some(4096),
                ..Default::default()
            },
        );
        let (mut id, mut args, mut text) = (String::new(), String::new(), String::new());
        while let Some(event) = tokio::time::timeout(Duration::from_secs(65), events.next())
            .await
            .unwrap()
        {
            let v = event.unwrap();
            if v["content_block"]["type"] == "tool_use" {
                assert!(turn == 0 && id.is_empty() && v["content_block"]["name"] == "read-exocore");
                id = v["content_block"]["id"].as_str().unwrap().to_string();
            }
            args.push_str(v["delta"]["partial_json"].as_str().unwrap_or_default());
            text.push_str(v["delta"]["text"].as_str().unwrap_or_default());
        }
        if turn == 1 {
            assert!(
                text.contains(&label),
                "model did not return the observed label"
            );
            return;
        }
        assert!(!id.is_empty(), "missing validated read call");
        let input: Value = serde_json::from_str(&args).unwrap();
        assert_eq!(input["filePath"], "probe.txt");
        let root = std::env::temp_dir().join(&label);
        fs::create_dir(&root).unwrap();
        fs::write(root.join("probe.txt"), &label).unwrap();
        let mut context = ToolContext {
            cwd: Some(root.clone()),
            ..Default::default()
        };
        let result =
            execute_tool_by_name("read", json!({"filePath":"probe.txt"}), Some(&mut context)).await;
        fs::remove_file(root.join("probe.txt")).unwrap();
        fs::remove_dir(root).unwrap();
        let result = result.unwrap();
        assert!(result.contains(&label));
        history.push(json!({"role":"assistant","content":"","tool_calls":[{"type":"function","id":id,"function":{"name":"read-exocore","arguments":args}}]}));
        history.push(json!({"role":"tool","tool_call_id":id,"content":result}));
        println!("One verified workspace read");
    }
}
