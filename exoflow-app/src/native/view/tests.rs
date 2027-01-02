use super::*;
use egui::{Event, Key, Modifiers, Pos2};

struct Session {
    ctx: egui::Context,
    view: View,
    state: Value,
    size: Vec2,
    busy: bool,
    targets: Vec<(String, Pos2)>,
    text_bounds: Vec<Rect>,
    game_profile: Option<tempfile::TempDir>,
}

impl Session {
    fn new() -> Self {
        let ctx = egui::Context::default();
        install(&ctx);
        Self {
            ctx,
            view: View::default(),
            state: json!({
                "session":"isolated",
                "username":"Alex",
                "model":"example",
                "commands":["/btw","/new"],
                "mcpNames":["exomotion","docs"],
                "workspace":"/workspace",
                "messages":[
                    {"id":1,"role":"user","text":"Read sample."},
                    {"id":2,"role":"tool","title":"Read sample", "calls":[
                        {"id":3,"title":"Read sample","text":"exoflow-unique-marker"}
                    ]}
                ]
            }),
            size: vec2(390., 844.),
            busy: false,
            targets: vec![],
            text_bounds: vec![],
            game_profile: None,
        }
    }
    fn render(&mut self, events: Vec<Event>) -> (Option<Value>, Vec<String>) {
        let mut result = None;
        let frame = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                events,
                ..Default::default()
            },
            |ui| {
                let mut app = Native {
                    view: &mut self.view,
                    state: &self.state,
                    action: None,
                    busy: self.busy,
                };
                if matches!(app.view.page, Page::MiniGames | Page::Game(_)) {
                    let root = self
                        .game_profile
                        .get_or_insert_with(|| tempfile::tempdir().unwrap());
                    games::show(&mut app, ui, root.path(), false);
                } else {
                    draw(&mut app, ui);
                }
                if app.action.is_some() {
                    assert!(result.is_none(), "double dispatch");
                    result = app.action;
                }
            },
        );
        self.targets.clear();
        self.text_bounds.clear();
        let labels = frame
            .shapes
            .into_iter()
            .filter_map(|v| {
                if let egui::Shape::Text(text) = v.shape {
                    // Unlabelled controls have no text geometry.
                    if !text.galley.text().trim().is_empty() {
                        self.text_bounds.push(text.visual_bounding_rect());
                    }
                    self.targets.push((
                        text.galley.text().to_owned(),
                        text.visual_bounding_rect().center(),
                    ));
                    Some(text.galley.text().to_owned())
                } else {
                    None
                }
            })
            .collect();
        (result, labels)
    }
    fn key(&mut self, key: Key) -> Option<Value> {
        self.render(vec![Event::Key {
            key,
            pressed: true,
            physical_key: None,
            modifiers: Modifiers::NONE,
            repeat: false,
        }])
        .0
    }
    fn click_local(&mut self, x: f32, y: f32) {
        assert!(
            self.click(x, y).is_none(),
            "navigation dispatched a runtime command"
        );
    }
    fn click(&mut self, x: f32, y: f32) -> Option<Value> {
        let mut result = None;
        let pos = pos2(x, y);
        for pressed in [true, false] {
            let (action, _) = self.render(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
            if let Some(action) = action {
                assert!(result.replace(action).is_none(), "double dispatch on click");
            }
        }
        result
    }
    fn details_visible(&mut self) -> bool {
        let (action, labels) = self.render(vec![]);
        assert!(action.is_none());
        labels.iter().any(|s| s.contains("exoflow-unique-marker"))
    }
}

#[test]
fn tool_disclosure_stays_local_through_resize_and_streaming() {
    let mut s = Session::new();
    assert!(!s.details_visible());
    s.click_local(330., 153.);
    assert!(!s.details_visible());
    s.click_local(330., 194.);
    assert!(s.details_visible());
    s.state["running"] = json!(true);
    s.state["stream"] = json!("More text…");
    for size in [
        vec2(1440., 844.),
        vec2(360., 844.),
        vec2(768., 844.),
        vec2(1024., 844.),
        vec2(844., 390.),
        vec2(390., 844.),
    ] {
        s.size = size;
        // Egui computes the scroll offset using the previous viewport; wait
        // one frame for the new scroll extent and hit targets to settle.
        assert!(s.render(vec![]).0.is_none());
        assert!(s.details_visible());
    }
    s.click_local(330., 153.);
    assert!(!s.details_visible());
    s.click_local(330., 153.);
    assert!(s.details_visible());
}

#[test]
fn partial_commands_complete_before_submit_and_a_busy_host_keeps_drafts() {
    let mut s = Session::new();
    s.view.text = "/b".into();
    s.view.input_focus = true;
    s.render(vec![]);
    assert!(s.key(Key::Enter).is_none());
    assert_eq!(s.view.text, "/btw ");
    s.view.text.push_str("hello");
    s.busy = true;
    s.render(vec![]);
    assert!(s.key(Key::Enter).is_none());
    assert_eq!(s.view.text, "/btw hello");
    s.busy = false;
    let op = s.key(Key::Enter).unwrap();
    assert_eq!(op["op"], "prompt");
    assert_eq!(op["text"], "/btw hello");
    assert!(s.view.text.is_empty());
}

#[test]
fn composer_shows_and_completes_slash_tool_and_workspace_suggestions() {
    let mut s = Session::new();
    s.state["files"] = json!([
        {"path":"src","dir":true},
        {"path":"src/main.rs","dir":false},
        {"path":"Cargo.toml","dir":false}
    ]);
    s.state["commands"] = json!(["/new", "/status"]);
    s.view.input_focus = true;

    for (typed, expected_suggestion, completed) in [
        ("/pe", "/pet  Describe your companion", "/pet "),
        ("@ex", "@exomotion", "@exomotion "),
        ("#s", "#src", "#src "),
    ] {
        s.view.text = typed.into();
        let (_, labels) = s.render(vec![]);
        assert!(
            labels.iter().any(|label| label == expected_suggestion),
            "{typed}: {labels:?}"
        );
        assert!(
            s.key(Key::Enter).is_none(),
            "completion must not submit {typed}"
        );
        assert_eq!(s.view.text, completed);
    }
}

#[test]
fn bare_triggers_accept_a_click_in_an_empty_workspace() {
    for size in [vec2(360., 720.), vec2(1190., 674.)] {
        for (draft, label, result) in [
            ("@", "@exomotion", "@exomotion "),
            ("#", "#.", "#. "),
            ("read　@d", "@docs", "read　@docs "),
            ("/pe", "/pet  Describe your companion", "/pet "),
        ] {
            let mut s = Session::new();
            s.size = size;
            s.view.input_focus = true;
            s.render(vec![]);
            s.render(vec![Event::Text(draft.into())]);
            s.render(vec![]);
            let point = s.targets.iter().find(|(t, _)| t == label).unwrap().1;
            s.click_local(point.x, point.y);
            assert_eq!(s.view.text, result);
        }
    }
}

#[test]
fn permission_escape_denies_only_the_visible_terminal_request() {
    let mut s = Session::new();
    s.state["permission"] = json!({"id":29,"text":"Write file?"});
    assert!(s.render(vec![]).0.is_none());
    assert!(s.key(Key::Enter).is_none());
    assert_eq!(
        s.key(Key::Escape),
        Some(json!({"op":"permission","id":29,"allow":false}))
    );
}

#[test]
fn shortcuts_fill_a_draft_without_sending_and_keep_original_model_ids() {
    let mut s = Session::new();
    s.state["messages"] = json!([]);
    s.state["models"] = json!([
        {"id":"example","label":"example"},
        {"id":"example-v4.1-flash-free"},
        {"id":"custom/exollmai-local","label":"My local model"}
    ]);
    s.view.text = "One more thing".into();
    s.render(vec![]);
    s.click_local(195., 366.);
    assert!(s.view.text.starts_with("One more thing\nRead the project"));
    let draft = s.view.text.clone();
    s.render(vec![]);
    s.click_local(121., 30.);
    s.tap("ExoLlmAI");
    s.shows("My local model");
    s.tap("All providers");
    s.tap("Exocore");
    let labels = s.render(vec![]).1;
    assert!(!labels.iter().any(|v| v == "My local model"));
    let p = s
        .targets
        .iter()
        .find(|(v, _)| v == "DeepSeek V4.1 Flash Free")
        .unwrap()
        .1;
    assert_eq!(
        s.click(p.x, p.y),
        Some(json!({"op":"model","id":"deepseek-v4.1-flash-free"}))
    );
    assert_eq!(s.view.text, draft);
    assert!(s.view.page == Page::Chat);
}

#[test]
fn usage_settings_and_mode_follow_the_terminal_snapshot() {
    let mut s = Session::new();
    s.state["tokens"] = json!(4271);
    s.state["context"] = json!(21);
    s.state["plan"] = json!(true);
    s.render(vec![]);
    s.click_local(308., 30.);
    let labels = s.render(vec![]).1;
    for label in ["4271", "Context used   ~21%", "Plan mode"] {
        assert!(labels.iter().any(|line| line == label), "{label}");
    }
    assert!(s.key(Key::Escape).is_none());
    s.render(vec![]);
    s.click_local(30., 30.);
    s.render(vec![]);
    s.click_local(352., 804.);
    assert!(s.view.page == Page::Settings);
    s.view.settings_query = "permissions".into();
    let labels = s.render(vec![]).1;
    assert!(labels.iter().any(|line| line == "Tool permissions"));
    assert!(!labels.iter().any(|line| line == "Appearance"));
    assert!(s.key(Key::Escape).is_none());
    s.render(vec![]);
    s.click_local(140., 30.);
    s.render(vec![]);
    assert_eq!(s.click(74., 215.), Some(json!({"op":"mode","plan":false})));
}

#[test]
fn workspace_directories_request_a_listing_and_file_taps_only_attach() {
    let mut s = Session::new();
    s.view.page = Page::Workspace;
    s.state["files"] = json!([{"path":"src","dir":true},{"path":"Cargo.toml","dir":false}]);
    s.render(vec![]);
    assert_eq!(s.click(104., 246.), Some(json!({"op":"list","path":"src"})));
    s.render(vec![]);
    s.click_local(104., 291.);
    assert!(s.view.page == Page::Chat);
    assert_eq!(s.view.attachments, ["Cargo.toml"]);
}

#[test]
fn app_appearance_syntax_and_devices_are_separate_local_routes() {
    for (route, target) in [
        ("/theme", Page::Appearance),
        ("/settings", Page::Settings),
        ("/usage", Page::Usage),
        ("/syntax", Page::Syntax),
        ("/devices", Page::Devices),
    ] {
        let mut s = Session::new();
        let mut app = Native {
            state: &s.state,
            view: &mut s.view,
            action: None,
            busy: false,
        };
        command(&mut app, route);
        assert!(app.action.is_none());
        assert!(app.view.page == target);
        assert!(s.key(Key::Escape).is_none());
        assert!(s.view.page == Page::Chat);
    }
}

#[test]
fn quick_menu_groups_all_four_models_under_exocore() {
    let mut s = Session::new();
    s.state["model"] = json!("example-v4.1-flash-free");
    s.state["models"] = json!([
        {"id":"sample-free"}, {"id":"demo-v2.6-flash-free"},
        {"id":"example-v4.1-flash-free"}, {"id":"example-3.5-lightning-free"}
    ]);
    s.render(vec![]);
    s.click_local(121., 30.);
    let providers = s.render(vec![]).1;
    assert!(!providers.iter().any(|v| v == "Big Pickle"));
    s.tap("Exocore");
    let labels = s.render(vec![]).1;
    for name in [
        "Sample Free",
        "Demo V2.6 Flash Free",
        "Example 3.5 Lightning Free",
    ] {
        assert!(labels.iter().any(|s| s == name), "{labels:?}");
    }
    let p = s
        .targets
        .iter()
        .find(|(v, _)| v == "Nemotron 3.5 Lightning Free")
        .unwrap()
        .1;
    assert_eq!(
        s.click(p.x, p.y),
        Some(json!({"op":"model","id":"example-3.5-lightning-free"}))
    );
}

#[test]
fn notices_expand_and_dismiss_without_entering_the_conversation() {
    let mut s = Session::new();
    s.state["messages"] = json!([]);
    s.render(vec![]);
    s.state["messages"] =
        json!([{"id":12,"role":"info","text":"Workspace summary\nNo tracked files"}]);
    let visible = s.render(vec![]).1;
    assert!(visible.iter().any(|t| t == "Workspace summary"));
    assert!(visible.iter().any(|t| t == "Hi, Alex!"));
    assert!(!visible.iter().any(|t| t.contains("tracked files")));
    s.click_local(99., 747.);
    assert!(
        s.render(vec![])
            .1
            .iter()
            .any(|t| t.contains("No tracked files"))
    );
    assert!(s.key(Key::Escape).is_none());
    assert!(
        !s.render(vec![])
            .1
            .iter()
            .any(|t| t.contains("Workspace summary"))
    );
    assert_eq!(
        s.state["messages"][0]["text"],
        "Workspace summary\nNo tracked files"
    );
}

#[test]
fn idle_thinking_and_exollmai_are_visible_on_mobile() {
    let mut s = Session::new();
    s.size = vec2(360., 806.);
    s.state["thinking"] = json!(true);
    s.shows("Thinking on");
    s.click_local(130., 30.);
    s.tap("ExoLlmAI");
    s.shows("Hosted instance");
    s.view.provider_url = "https://example.org".into();
    s.render(vec![]);
    let pos = s.targets.iter().find(|(v, _)| v == "Connect").unwrap().1;
    assert_eq!(
        s.click(pos.x, pos.y),
        Some(json!({"op":"prompt","text":"/models exollmai https://example.org"}))
    );
}

#[test]
fn options_offers_attachments_permissions_and_settings() {
    let mut s = Session::new();
    s.render(vec![]);
    s.click_local(35., 808.);
    assert!(s.view.page == Page::Options);
    let labels = s.render(vec![]).1;
    for item in ["Settings", "Tool permissions", "Attach text or code files"] {
        assert!(labels.iter().any(|x| x == item), "{labels:?}");
    }
    assert!(
        !labels
            .iter()
            .any(|x| x == "Model and mode" || x == "New chat")
    );
    s.click_local(82., 796.);
    assert!(s.view.page == Page::Settings);
}

#[test]
fn sunset_view_survives_live_resize_while_preserving_a_draft() {
    let mut s = Session::new();
    let profile = tempfile::tempdir().unwrap();
    std::fs::write(
        profile.path().join("appearance.json"),
        r#"{"version":1,"style":"2027"}"#,
    )
    .unwrap();
    s.view.prefs.load(profile.path());
    s.state["messages"] = json!([]);
    s.view.text = "Keep this draft".into();
    for size in [
        vec2(320., 260.),
        vec2(360., 740.),
        vec2(390., 844.),
        vec2(844., 390.),
        vec2(768., 720.),
        vec2(1024., 768.),
        vec2(1440., 900.),
    ] {
        s.size = size;
        for mode in ["dark", "light"] {
            s.state["mobileUi"] = json!({"themeChoice":mode});
            for page in [Page::Chat, Page::Quick, Page::Appearance, Page::Options] {
                s.view.page = page;
                let (op, labels) = s.render(vec![]);
                assert!(op.is_none());
                assert!(!labels.iter().any(|l| l == "Accent"));
                assert_eq!(s.view.text, "Keep this draft");
            }
        }
    }
}

impl Session {
    fn tap(&mut self, label: &str) {
        self.render(vec![]);
        let (_, p) = self
            .targets
            .iter()
            .find(|(s, _)| s == label)
            .unwrap_or_else(|| panic!("Missing {label} in {:?}", self.targets));
        self.click_local(p.x, p.y);
    }
    fn shows(&mut self, needle: &str) {
        let (action, labels) = self.render(vec![]);
        assert!(action.is_none());
        assert!(
            labels.iter().any(|s| s.contains(needle)),
            "Missing {needle} in {labels:?}"
        );
    }
    fn card(&mut self, data: Value) {
        let body = format!("Here you go.\n```exoflow\n{data}\n```");
        self.state["messages"] = json!([{"role":"assistant","id":42,"text":body}]);
    }
}

#[test]
fn interactive_tabs_keep_independent_state_and_only_fill_reviewed_drafts() {
    let mut s = Session::new();
    s.card(json!({"title":"Revision","color":"#ff8042","tabs":[
        {"title":"Try","blocks":[{"type":"quiz","questions":[{"question":"2+2","choices":["Three","Four"],"answer":1,"hint":"Count","explanation":"Two pairs."}]}]},
        {"title":"Flip cards","blocks":[{"type":"flashcards","items":[{"front":"Front","back":"Reverse"}]}]},
        {"title":"Feedback","blocks":[{"type":"form","fields":[{"label":"Level","options":["Easy","Hard"]}]}]}
    ]}));
    s.shows("Revision");
    s.tap("Hint");
    s.shows("Count");
    s.tap("B    Four");
    s.shows("Two pairs.");
    s.tap("Results");
    s.shows("Score   1 / 1");
    s.tap("Flip cards");
    s.tap("Flip");
    s.shows("Reverse");
    s.size = vec2(360., 800.);
    s.tap("Try");
    s.shows("Score   1 / 1");
    s.tap("Try again");
    s.shows("Question 1");
    s.tap("Feedback");
    s.tap("Easy");
    s.view.text = "Don't overwrite".into();
    s.tap("Review in draft");
    assert_eq!(s.view.text, "Don't overwrite");
    s.view.text.clear();
    s.tap("Review in draft");
    assert!(s.view.text.contains("Level — Easy"));
}

#[test]
fn compact_sections_and_streaming_cards_are_local() {
    let mut s = Session::new();
    s.state["messages"] = json!([{"id":14,"role":"compact","automatic":true,"estimated":true,"previous":4000,"current":1000,"text":"OBJECTIVE\nShip\nNEXT MOVE\nBuild the app"}]);
    s.shows("75.00% reduction");
    s.shows("Automatic · estimated tokens");
    s.tap("Expand all");
    s.shows("Build the app");
    s.tap("Collapse all");
    s.state["stream"] = json!("Loading\n```exoflow\n{\"title\":\"Partial");
    s.shows("Preparing interactive");
    assert!(!s.render(vec![]).1.iter().any(|s| s.contains("Partial")));
    s.state["stream"] = Value::Null;
    s.card(json!({"title":"Unsupported","blocks":[{"type":"shell","command":"sh"}]}));
    s.shows("Unsupported card");
}

#[test]
fn supported_blocks_render_in_phone_and_desktop_chat() {
    let mut s = Session::new();
    for block in [
        json!({"type":"text","text":"Simple"}),
        json!({"type":"stats","items":[{"label":"A","value":"42"}]}),
        json!({"type":"bars","items":[{"label":"A","value":42}],"unit":"%"}),
        json!({"type":"line","items":[{"label":"X","value":-1},{"label":"Y","value":0}]}),
        json!({"type":"flow","nodes":[{"label":"A"},{"label":"B"}],"edges":[[0,1]]}),
        json!({"type":"notes","items":[{"title":"Objectives","notes":["One"]}]}),
        json!({"type":"list","items":[{"title":"One","detail":"New"}]}),
        json!({"type":"drawing","paths":[{"points":[[10,10],[40,50]]}],"labels":[{"x":10,"y":20,"text":"abc"}]}),
        json!({"type":"table","columns":["A","B","C","D"],"rows":[["a","b","c","d"]]}),
        json!({"type":"quadratic","a":1,"b":2,"c":3}),
        json!({"type":"triangle","a":3,"b":4}),
        json!({"type":"math","latex":"x^2"}),
    ] {
        s.card(json!({"title":"Exam","blocks":[block]}));
        for w in [360., 390., 768., 1024., 1440.] {
            s.size = vec2(w, 844.);
            s.shows("Exam");
            let labels = s.render(vec![]).1;
            assert!(
                !labels.iter().any(|s| s.contains("Unsupported card")),
                "{block}"
            );
        }
    }
}

#[test]
fn study_reply_can_be_reviewed_and_dismissed_without_a_runtime_action() {
    let mut s = Session::new();
    s.state["messages"] = json!([{"role":"assistant","notebook":true,"text":"Topics:\n1. Routing\n2. HTTP\n3. Middleware\n\nDone."}]);
    s.shows("Save to Notebook?");
    s.shows("0 of 3 reviewed");
    s.tap("2. HTTP");
    s.shows("1 of 3 reviewed");
    s.tap("Hide list");
    s.shows("Show list");
    s.tap("Show list");
    s.shows("1 of 3 reviewed");
    s.tap("Not now");
    assert!(!s.render(vec![]).1.iter().any(|v| v == "Save note"));
    s.state["messages"] = json!([{"id":5,"role":"assistant","text":"```exoflow\n{\"title\":\"Second lesson\",\"blocks\":[]}\n```"}]);
    s.shows("Save to Notebook");
}
#[test]
fn full_access_requires_explicit_selection_and_effort_dispatches_to_host() {
    let mut s = Session::new();
    s.state["effort"] =
        json!({"profile":true,"levels":["low","medium","high","xhigh","max"],"selected":"xhigh"});
    s.render(vec![]);
    s.click_local(310., 808.);
    s.shows("XHigh");
    let (_, p) = s.targets.iter().find(|(t, _)| t == "XHigh").unwrap();
    assert_eq!(
        s.click(p.x, p.y),
        Some(json!({"op":"prompt","text":"/effort"}))
    );
    s.state["picker"] = json!({"id":9,"kind":"FullAccessConfirm","title":"Full access","items":["Cancel","Allow full access"]});
    s.shows("Dangerous mode");
    assert!(s.key(Key::Enter).is_none());
    let (_, p) = s.targets.iter().find(|(t, _)| t == "Cancel").unwrap();
    assert_eq!(
        s.click(p.x, p.y),
        Some(json!({"op":"pick","index":0,"id":9,"toggle":false}))
    );
}
#[test]
fn inline_approval_hides_raw_body_and_resets_on_new_request() {
    let mut s = Session::new();
    s.state["permission"] = json!({"id":21,"text":"legacy payload","preview":{"title":"Create file","target":"a.md","fields":[{"label":"Content","value":"Review me"}]}});
    s.shows("Create file");
    s.tap("Review details");
    s.shows("Review me");
    s.state["permission"]["id"] = json!(22);
    assert!(
        !s.render(vec![])
            .1
            .iter()
            .any(|v| v.contains("Review me") || v.contains("legacy payload"))
    );
    let (_, p) = s.targets.iter().find(|(t, _)| t == "Allow once").unwrap();
    assert_eq!(
        s.click(p.x, p.y),
        Some(json!({"op":"permission","id":22,"allow":true}))
    );
}

#[test]
fn plain_markdown_sections_keep_their_content_at_phone_width() {
    let mut s = Session::new();
    s.size = vec2(360., 780.);
    s.state["messages"] = json!([{"role":"assistant","text":"## Routes\nGET /notes\n## Headers\nAccept\n\n1. Configure a middleware function that wraps each incoming HTTP request\n2. Pass the context\n3. Return"}]);
    s.shows("GET /notes");
    s.shows("Accept");
    s.shows("0 of 3 reviewed");
    for bounds in &s.text_bounds {
        assert!(
            bounds.left() >= 0. && bounds.right() <= s.size.x,
            "{bounds:?}"
        );
    }
}

#[test]
fn code_fences_inside_notes_are_copyable_without_nested_cards() {
    let mut s = Session::new();
    let code = "**Example**\n```js\napp.get('/notes', list)\n```";
    s.card(json!({"title":"Routing","blocks":[{"type":"notes","items":[{"title":"Endpoints","notes":[code]}]}]}));
    s.shows("Copy code");
    s.shows("app.get");
}

#[test]
fn responsive_facts_and_picker_rows_stay_inside_screen() {
    let mut s = Session::new();
    let facts = json!({"type":"stats","items":[{"label":"Born","value":"12 December 1996, London"},{"label":"Citizenship","value":"British, later an American citizen"},{"label":"Work","value":"Feature films"},{"label":"Years","value":"1925–1976"}]});
    s.card(json!({"title":"Overview","color":"#B03A2E","blocks":[facts]}));
    for width in [320., 360., 390., 768., 1024., 1440.] {
        s.size = vec2(width, 844.);
        s.shows("American citizen");
        assert!(
            s.text_bounds
                .iter()
                .all(|r| r.left() >= 0. && r.right() <= width)
        );
    }
    s.size = vec2(360., 780.);
    s.state["picker"] = json!({"id":70,"kind":"Effort","selected":1,"items":["low","medium","high","xhigh","max","default"]});
    s.state["effort"] = json!({"selected":"medium","profile":true});
    s.shows("Agent effort");
    let (_, p) = s.targets.iter().find(|(t, _)| t == "XHigh").unwrap();
    assert_eq!(
        s.click(p.x, p.y),
        Some(json!({"op":"pick","index":3,"id":70,"toggle":false}))
    );
    s.state["picker"] = json!({"id":71,"kind":"Access","title":"Access · Workspace","selected":0,"items":["Ask","Read only","Workspace","Full access"]});
    s.shows("Tool permissions");
    let (_, p) = s.targets.iter().find(|(t, _)| t == "Full access").unwrap();
    assert_eq!(
        s.click(p.x, p.y),
        Some(json!({"op":"pick","index":3,"id":71,"toggle":false}))
    );
}

#[test]
fn settings_search_uses_live_host_controls_and_persists_local_styles() {
    let mut s = Session::new();
    let profile = tempfile::tempdir().unwrap();
    s.view.prefs.load(profile.path());
    s.view.pet.load(profile.path());
    s.view.page = Page::Settings;
    s.view.settings_query = "theme".into();
    s.tap("Theme");
    assert!(s.view.page == Page::Appearance);
    s.tap("Mist");
    s.tap("Glass");
    let mut restored = View::default();
    restored.prefs.load(profile.path());
    assert_eq!(restored.prefs.palette_name(), "Mist");
    assert_eq!(restored.prefs.icons, 2);
    s.render(vec![]);
    let light = s.targets.iter().find(|(t, _)| t == "Light").unwrap().1;
    assert_eq!(
        s.click(light.x, light.y),
        Some(json!({"op":"preferences","mobileUi":{"themeChoice":"light"}}))
    );
    s.view.page = Page::Settings;
    s.view.settings_query = "pets".into();
    s.tap("Pets");
    assert!(s.view.page == Page::Pets);
    s.tap("Pip");
    s.tap("Custom");
    s.shows("Quiet mode");
    let mut loaded = View::default();
    loaded.pet.load(profile.path());
    assert_eq!(fox::name(&loaded), "Pip");
    s.click_local(30., 30.);
    assert!(s.view.page == Page::Settings);
    s.view.settings_query = "update".into();
    s.tap("About ExoFlow");
    assert!(s.view.page == Page::Updates);
}

#[test]
fn settings_and_pets_reflow_in_compact_windows() {
    let mut s = Session::new();
    for (w, h) in [
        (320., 580.),
        (360., 640.),
        (390., 844.),
        (768., 360.),
        (1024., 768.),
        (1440., 900.),
    ] {
        s.size = vec2(w, h);
        for page in [Page::Settings, Page::Appearance, Page::Pets] {
            s.view.page = page;
            let (op, _) = s.render(vec![]);
            assert!(op.is_none());
            for r in &s.text_bounds {
                assert!(
                    r.left() >= -1. && r.right() <= w + 1.,
                    "width {w}, text bounds {r:?}"
                );
            }
        }
    }
}

#[test]
fn pet_shortcut_preserves_chat_and_opens_without_dispatch() {
    for width in [320., 360., 390., 620., 768.] {
        let mut s = Session::new();
        let profile = tempfile::tempdir().unwrap();
        s.view.pet.load(profile.path());
        s.size.x = width;
        s.state["effort"] = json!({"levels":["medium"],"selected":"medium"});
        s.state["running"] = json!(true);
        if width < 540. {
            let labels = s.render(vec![]).1;
            assert!(!labels.iter().any(|v| v == "Medium"));
            s.click_local(width - 79., 808.);
        }
        s.shows("Medium");
        s.view.attachments.push("notes.md".into());
        s.view.text = "draft".into();
        s.shows("Medium");
        if width >= 620. {
            s.tap("Change pet");
        } else {
            let (_, effort) = s.targets.iter().find(|(t, _)| t == "Medium").unwrap();
            s.click_local(effort.x - 57., effort.y);
        }
        assert!(s.view.page == Page::Pets, "width {width}");
        s.tap("Mochi");
        s.click_local(30., 30.);
        assert!(s.view.page == Page::Chat);
        assert_eq!(fox::name(&s.view), "Mochi");
        assert_eq!(s.view.text, "draft");
        assert_eq!(s.view.attachments, ["notes.md"]);
    }
}

#[test]
fn disabled_pet_can_be_enabled_from_composer_without_effort() {
    let mut s = Session::new();
    let profile = tempfile::tempdir().unwrap();
    s.view.pet.load(profile.path());
    s.state["mobileUi"] = json!({"petEnabled": false, "shellStyle": 2});
    s.size.x = 620.;
    s.tap("Change pet");
    s.shows("Pip");
    let (_, pip) = s.targets.iter().find(|(t, _)| t == "Pip").unwrap();
    assert_eq!(
        s.click(pip.x, pip.y),
        Some(json!({"op":"preferences", "mobileUi":{"petEnabled":true,"shellStyle":2}}))
    );
}

#[test]
fn settings_notice_groups_values_wraps_and_hides_key_material() {
    let mut s = Session::new();
    s.render(vec![]);
    let report = "Settings\naccessMode             Full access\nmodel                  owner/custom-very-long-model-identifier-for-small-phone-windows\ncontextLimit           auto\nautoWebSearch          OFF\nsubagentCount          5\nsubagentEnabled        ON\nanimationSpeed         100\nretentionDays          0\nexocoreApiKey          secret-should-never-render\n\nTool history · F6 or Ctrl+O";
    s.state["messages"] = json!([{"id":9,"role":"info","text":report}]);
    s.shows("Settings overview");
    s.shows("Full access");
    s.shows("Automatic");
    // A wrapped model and an open Agent group put the key row below the viewport.
    s.tap("Agent");
    s.tap("Storage & services");
    s.shows("Configured");
    s.shows("Keep all");
    for width in [320., 360., 390., 620.] {
        s.size.x = width;
        let (action, texts) = s.render(vec![]);
        assert!(action.is_none());
        assert!(
            !texts
                .iter()
                .any(|t| t.contains("secret-should-never-render"))
        );
        assert!(texts.iter().any(|t| t == "Configured"));
        assert!(
            s.text_bounds
                .iter()
                .all(|r| r.left() >= -1. && r.right() <= width + 1.)
        );
    }
    s.tap("Storage & services");
    assert!(!s.render(vec![]).1.iter().any(|t| t == "Configured"));
    s.tap("Expand all");
    s.shows("Agent count");
    s.shows("custom-very-long");
    s.tap("Collapse all");
    assert!(!s.render(vec![]).1.iter().any(|t| t == "Permissions"));
    assert!(s.key(Key::Escape).is_none());
    assert!(!s.render(vec![]).1.iter().any(|t| t == "Settings overview"));
}

#[test]
fn drawer_shortcuts_keep_search_and_drafts_independent() {
    for target in ["Notebook", "Skills & plugins", "Mini Games"] {
        let mut s = Session::new();
        s.view.text = "draft".into();
        s.view.page = Page::Drawer;
        s.shows("Notebook");
        s.click_local(300., 807.);
        s.shows("Search chats");
        s.shows(target);
        if target == "Skills & plugins" {
            let point = s.targets.iter().find(|(name, _)| name == target).unwrap().1;
            assert_eq!(
                s.click(point.x, point.y),
                Some(json!({"op":"prompt","text":"/plugins"}))
            );
        } else {
            s.tap(target);
            assert!(
                s.view.page
                    == if target == "Mini Games" {
                        Page::MiniGames
                    } else {
                        Page::Notebook
                    }
            );
        }
        assert_eq!(s.view.text, "draft");
    }
}

#[test]
fn disconnected_chess_reflows_and_offers_local_two_player_game() {
    let mut s = Session::new();
    s.view.page = Page::MiniGames;
    s.tap("Chess");
    s.shows("Difficulty");
    s.tap("Club");
    s.tap("Play");
    for size in [
        vec2(320., 640.),
        vec2(360., 740.),
        vec2(844., 390.),
        vec2(1440., 900.),
        vec2(390., 844.),
    ] {
        s.size = size;
        s.shows("Chess");
        s.shows("Your move");
        for rect in &s.text_bounds {
            assert!(
                rect.left() >= -1. && rect.right() <= size.x + 1.,
                "{rect:?} at {size:?}"
            );
        }
    }
    s.tap("New");
    s.tap("Two players");
    s.tap("Play");
    s.shows("White to move");
    s.click_local(357., 28.);
    s.click_local(218., 430.);
    s.click_local(218., 338.);
    s.shows("Black to move");
    s.tap("Undo");
    s.shows("White to move");
    s.tap("Redo");
    s.shows("Black to move");
    s.tap("Resign");
    s.shows("Keep playing");
    let point = s
        .targets
        .iter()
        .filter(|(name, _)| name == "Resign")
        .last()
        .unwrap()
        .1;
    s.click_local(point.x, point.y);
    s.shows("Black resigned");
    s.tap("Undo");
    s.shows("Black to move");
    s.tap("Redo");
    s.shows("Black resigned");
}

#[test]
fn games_library_reopens_a_board_and_returns_to_the_drawer() {
    let mut s = Session::new();
    s.view.page = Page::Drawer;
    s.view.text = "unsent".into();
    s.tap("Mini Games");
    for size in [
        vec2(320., 640.),
        vec2(844., 390.),
        vec2(1440., 900.),
        vec2(390., 844.),
    ] {
        s.size = size;
        s.shows("Mini Games");
        s.shows("Chess");
        s.shows("Play");
        assert!(
            s.text_bounds
                .iter()
                .all(|r| r.left() >= -1. && r.right() <= size.x + 1.)
        );
    }
    // The miniature is part of the launch target, never an active board.
    s.click_local(190., 150.);
    s.shows("Difficulty");
    s.tap("Two players");
    s.tap("Play");
    s.click_local(357., 28.);
    s.click_local(218., 430.);
    s.click_local(218., 338.);
    s.shows("Black to move");
    assert!(s.key(Key::Escape).is_none());
    s.shows("Continue");
    s.shows("Black to play");
    s.tap("Continue");
    s.shows("Black to move");
    s.click_local(30., 28.);
    s.shows("Mini Games");
    assert!(s.key(Key::Escape).is_none());
    assert!(s.view.page == Page::Drawer);
    assert_eq!(s.view.text, "unsent");
}

#[test]
fn thinking_timeline_is_local_and_keeps_expanded_steps() {
    let mut s = Session::new();
    s.state["messages"] = json!([
        {"role":"user","id":1,"text":"Date?"},
        {"role":"thinking","id":2,"running":true,"title":"Model","outcome":"Waiting for the model"},
    ]);
    s.shows("Thinking…");
    s.tap("Thinking…");
    s.shows("Waiting for the model");
    s.state["messages"][1] = json!({"role":"thinking","id":2,"ms":3000,"signaled":true,"text":"Check local time.","outcome":"Requested tools","title":"Model"});
    s.state["messages"].as_array_mut().unwrap().extend([
        json!({"role":"tool","id":3,"title":"Ran date","text":"Saturday"}),
        json!({"role":"thinking","id":4,"ms":405,"title":"Model","outcome":"Response received"}),
        json!({"role":"assistant","id":5,"text":"Hi!"}),
    ]);
    s.shows("Check local time.");
    s.tap("Thinking · 1 tool call");
    assert!(
        !s.render(vec![])
            .1
            .iter()
            .any(|s| s.contains("Check local time."))
    );
    s.tap("Thinking · 1 tool call");
    s.size = vec2(360., 800.);
    s.shows("Check local time.");
    s.shows("405 ms");
    s.shows("Hi!");
}

#[test]
fn compact_composer_preserves_spaces_and_targets_the_original_turn() {
    let mut s = Session::new();
    s.render(vec![]);
    s.view.input_focus = true;
    s.view.text = "keep".into();
    s.view.editing = Some(1);
    s.render(vec![]);
    assert!(s.key(Key::Space).is_none());
    assert!(s.render(vec![Event::Text(" typing".into())]).0.is_none());
    assert_eq!(s.view.text, "keep typing");
    s.click_local(310., 808.);
    assert!(s.view.shortcuts_open);
    s.click_local(310., 808.);
    assert!(!s.view.shortcuts_open);
    assert_eq!(
        s.click(355., 808.),
        Some(
            json!({"op":"edit_prompt","message":1,"session":"isolated","text":"keep typing","files":[]})
        )
    );
    assert!(s.view.editing.is_none());
}
