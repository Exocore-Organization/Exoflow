//! Opt-in test. Never attaches to a running editor or reads its library.
use exoflow_sdk::{McpManager, McpServerConfig, ToolContext, mcp::exomotion};
use serde_json::{Value, json};
use std::{fs, path::PathBuf, time::Duration};

async fn tool(m: &McpManager, ctx: &ToolContext, name: &str, args: Value) -> Value {
    let result = m.call_tool("editor", name, args, Some(ctx)).await.unwrap();
    assert_ne!(
        result["isError"], true,
        "{name} failed: {}",
        result["content"][0]["text"]
    );
    result["structuredContent"].clone()
}

#[tokio::test]
#[ignore = "requires EXOFLOW_TEST_EDITOR set to an absolute path to a trusted ExoMotion binary"]
async fn disposable_editor() {
    let exe = PathBuf::from(std::env::var_os("EXOFLOW_TEST_EDITOR").unwrap());
    assert!(exe.is_absolute() && exe.is_file());
    let root = std::env::temp_dir().join(format!(
        "exo-edit-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let cfg:McpServerConfig=serde_json::from_value(json!({"command":exe,"args":["mcp-stdio"],"env":{"HOME":root,"USERPROFILE":root,"EXOMOTION_PROJECTS_DIR":root.join("editor")}})).unwrap();
    let ctx = ToolContext {
        cwd: Some(root.clone()),
        allow_mcp_calls: true,
        timeout: Some(Duration::from_secs(10)),
        ..Default::default()
    };
    let m = McpManager::new();
    assert!(m.connect_server("editor", cfg.clone(), None).await.is_err());
    m.connect_server("editor", cfg.clone(), Some(&ctx))
        .await
        .unwrap();
    let tools = m
        .list_tools("editor", Duration::from_secs(5))
        .await
        .unwrap();
    exomotion::verify(&m.server_info("editor").await.unwrap(), &tools).unwrap();
    println!("{} discovered tools", tools.len());
    tool(&m, &ctx, "home_get", json!({})).await;
    tool(&m, &ctx, "media_list", json!({})).await;
    for topic in ["media", "editing", "effects", "timeline"] {
        tool(&m, &ctx, "skill_read", json!({"topic":topic})).await;
    }
    let project = tool(
        &m,
        &ctx,
        "project_create",
        json!({"title":"ExoFlow smoke","width":640,"height":360,"fps":30}),
    )
    .await;
    let layer=tool(&m,&ctx,"layer_add",json!({"kind":"shape","shape":"rectangle","name":"Marker","start_frame":0,"end_frame":480,"color":[0,230,118,255]})).await;
    let id = layer["layer"]["id"].as_str().unwrap();
    let edited = tool(
        &m,
        &ctx,
        "layer_update",
        json!({"layer_id":id,"properties":{"rotation":25,"name":"Edited"}}),
    )
    .await;
    assert_eq!(edited["name"], "Edited");
    tool(
        &m,
        &ctx,
        "effect_list",
        json!({"layer_id":id,"preview_supported":true}),
    )
    .await;
    tool(
        &m,
        &ctx,
        "layer_effect_add",
        json!({"layer_id":id,"effect_type":"boxblur","parameters":{"strength":0.05}}),
    )
    .await;
    let seek = tool(&m, &ctx, "timeline_set_playhead", json!({"frame":30})).await;
    assert_eq!(seek["frame"], 30);
    let check = tool(&m, &ctx, "timeline_review", json!({})).await;
    assert_eq!(check["layers"][0]["supported_effects"], 1);
    let preview = m
        .call_tool(
            "editor",
            "project_preview",
            json!({"project_id":project["id"],"frame":30,"max_size":480,"compare_layer_id":id}),
            Some(&ctx),
        )
        .await
        .unwrap();
    let changed = preview["structuredContent"]["effect_check"]["changed_pixels"]
        .as_u64()
        .unwrap();
    assert!(changed > 0);
    let saved = exomotion::save_preview(&preview).unwrap();
    println!("{changed} changed pixels. Saved {}", saved.display());
    let error = m
        .call_tool(
            "editor",
            "layer_update",
            json!({"layer_id":"does-not-exist","properties":{"rotation":35}}),
            Some(&ctx),
        )
        .await
        .unwrap();
    assert_eq!(error["isError"], true);
    m.disconnect_all().await.unwrap();
    m.connect_server("editor", cfg, Some(&ctx)).await.unwrap();
    let restored = tool(&m, &ctx, "project_get", json!({})).await;
    assert_eq!(restored["id"], project["id"]);
    let layers = tool(&m, &ctx, "layer_list", json!({})).await;
    assert_eq!(layers["layers"][0]["name"], "Edited");
    assert_eq!(layers["layers"][0]["effects"].as_array().unwrap().len(), 1);
    m.disconnect_all().await.unwrap();
    fs::remove_dir_all(&root).unwrap();
}
