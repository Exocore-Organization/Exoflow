//! Capture TestBackend cells without requiring a display server or terminal emulator.
use super::*;
use ratatui::{Terminal, backend::TestBackend};
use std::fmt::Write;
#[test]
fn responsive_frames() {
    let mut terminal = Terminal::new(TestBackend::new(100, 32)).unwrap();
    let mut app = App::new("Alex".into(), None, None, false, false);
    app.cwd = PathBuf::from("exoFlow-rs");
    app.model = "deepseek-free".into();
    app.refresh_model_label();
    for (w, h, label) in [
        (100, 32, "desktop"),
        (38, 26, "mobile"),
        (20, 9, "tiny"),
        (1, 1, "cell"),
        (80, 24, "resize"),
        (90, 23, "access"),
        (53, 29, "theme"),
        (53, 25, "effort"),
        (53, 31, "plugins"),
        (53, 31, "usage"),
        (53, 30, "status"),
        (53, 24, "mentions"),
    ] {
        app.picker = None;
        app.status.clear();
        if label == "mentions" {
            app.insert_text("@exo", false);
        }
        if matches!(
            label,
            "access" | "theme" | "effort" | "plugins" | "usage" | "status"
        ) {
            app.submit(format!("/{label}"));
        }
        if label == "access" {
            app.picker.as_mut().unwrap().selected = 3;
        }
        let area = Rect::new(0, 0, w, h);
        terminal.backend_mut().resize(w, h);
        terminal.resize(area).unwrap();
        let frame = terminal.draw(|f| draw(f, &mut app)).unwrap();
        let buf = frame.buffer;
        assert_eq!(buf.content.len(), w as usize * h as usize);
        if w < 36 {
            continue;
        }
        let text = buf.content.iter().map(|c| c.symbol()).collect::<String>();
        assert!(text.contains("ExoFlow Agent"));
        if label == "access" {
            assert!(text.contains("Read only") && text.contains("Workspace"));
            assert!(text.contains("Full access") && text.contains("without prompts"));
        }
        if label == "theme" {
            assert!(text.contains("let ready") && text.contains("fn greet"));
        }
        if label == "effort" {
            assert!(text.contains("medium") && text.contains("high") && !text.contains("xhigh"));
        }
        if label == "mentions" {
            assert!(text.contains("@exomotion") && text.contains("Plugin"));
        }
        if label == "plugins" {
            assert!(text.contains("exomotion") && text.contains("search"));
        }
        if label == "resize" {
            continue;
        }
        capture(label, buf);
    }
}

fn capture(label: &str, buf: &ratatui::buffer::Buffer) {
    let Some(dir) = std::env::var_os("EXOFLOW_SNAPSHOTS") else {
        return;
    };
    let (w, h) = (buf.area.width, buf.area.height);
    assert_eq!(Depth::detect(), Depth::Rgb);
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}" font-family="DejaVu Sans Mono,monospace" font-size="15">"#,
        w * 9,
        h * 18
    );
    for y in 0..h {
        for x in 0..w {
            let cell = &buf[(x, y)];
            let (x, y) = (x * 9, y * 18);
            let (fg, bg) = (color_hex(cell.fg), color_hex(cell.bg));
            write!(
                svg,
                "<rect x='{x}' y='{y}' width='9' height='18' fill='{bg}'/>"
            )
            .unwrap();
            match cell.symbol() {
                " " => {}
                symbol @ ("▀" | "▄" | "█") => {
                    write!(
                        svg,
                        "<rect x='{x}' y='{}' width='9' height='{}' fill='{fg}'/>",
                        if symbol == "▄" { y + 9 } else { y },
                        if symbol == "█" { 18 } else { 9 }
                    )
                    .unwrap();
                }
                symbol => {
                    let escaped = symbol
                        .replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;");
                    let weight = if cell.modifier.contains(Modifier::BOLD) {
                        "bold"
                    } else {
                        "normal"
                    };
                    write!(
                        svg,
                        "<text x='{x}' y='{}' font-weight='{weight}' fill='{fg}'>{escaped}</text>",
                        y + 14
                    )
                    .unwrap();
                }
            }
        }
    }
    svg.push_str("</svg>");
    std::fs::write(PathBuf::from(&dir).join(format!("{label}.svg")), svg).unwrap();
}

#[test]
fn tab_navigation_preserves_cursor_and_does_not_add_messages() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut app = App::new("Alex".into(), None, None, false, false);
    let key = |app: &mut App, code| app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
    for (code, expect) in [
        (KeyCode::Right, Some(PickerKind::Agents)),
        (KeyCode::Right, Some(PickerKind::Tasks)),
        (KeyCode::Right, None),
        (KeyCode::Left, Some(PickerKind::Tasks)),
        (KeyCode::Left, Some(PickerKind::Agents)),
        (KeyCode::Left, None),
    ] {
        key(&mut app, code);
        assert_eq!(app.picker.as_ref().map(|p| p.kind), expect);
        assert!(app.messages.is_empty());
    }
    app.insert_text("prompt", false);
    key(&mut app, KeyCode::Left);
    assert_eq!(app.cursor, 5);
    assert!(app.picker.is_none());
}
#[test]
fn queued_followup_previews_stay_above_editable_drafts() {
    let mut app = App::new("Alex".into(), None, None, false, false);
    app.model = "chatgpt-free".into();
    app.cwd = PathBuf::from("ExoShop");
    app.refresh_model_label();
    app.push_message(DisplayMessage::new(
        MessageRole::User,
        app.username.clone(),
        "Verify the shop server.".into(),
    ));
    app.is_loading = true;
    app.status = "Reading".into();
    app.submit("Also check /api/products".into());
    app.submit("Check empty results too.".into());
    app.insert_text("And the home page", false);
    for width in [32, 40, 53, 60, 80, 100, 120] {
        let mut term = Terminal::new(TestBackend::new(width, 24)).unwrap();
        let f = term.draw(|frame| draw(frame, &mut app)).unwrap();
        let text = f
            .buffer
            .content
            .iter()
            .map(|c| c.symbol())
            .collect::<String>();
        let queue = text.find("2 queued · /queue").unwrap();
        let draft = text.find("And the home page").unwrap();
        assert!(queue < draft && !text.contains("Check empty results too."));
        if width == 53 {
            assert!(text.contains("Also check /api/products"));
            capture("queue", f.buffer);
        }
    }
}
#[test]
fn loading_state_is_above_the_composer_and_disappears_when_done() {
    let mut app = App::new("Alex".into(), None, None, false, false);
    let mut terminal = Terminal::new(TestBackend::new(53, 24)).unwrap();
    app.model = "deepseek-free".into();
    app.cwd = PathBuf::from("exoFlow-rs");
    app.push_message(DisplayMessage::new(
        MessageRole::User,
        app.username.clone(),
        "Paki read ang #src/".into(),
    ));
    app.is_loading = true;
    app.status = "Reading".into();
    app.working_since = Some(std::time::Instant::now());
    let f = terminal.draw(|f| draw(f, &mut app)).unwrap();
    let before = f
        .buffer
        .content
        .iter()
        .take(app.last_composer_area.y as usize * 53)
        .map(|c| c.symbol())
        .collect::<String>();
    assert!(before.contains("Reading") && before.contains("queue"));
    assert_eq!(before.matches("ExoFlow Agent").count(), 1);
    assert!(!before.contains("◆ ExoFlow Agent"));
    assert!(before.contains("Conversation"));
    assert_eq!(app.last_home_area.bottom(), app.last_transcript_area.y);
    assert!(before.contains("Paki read ang #src/"));
    capture("chat", f.buffer);
    app.status.clear();
    app.is_loading = false;
    let f = terminal.draw(|f| draw(f, &mut app)).unwrap();
    let after = f
        .buffer
        .content
        .iter()
        .map(|c| c.symbol())
        .collect::<String>();
    assert!(!after.contains("Reading"));
    assert_eq!(after.matches("ExoFlow Agent").count(), 1);
    assert!(!after.contains("◆ ExoFlow Agent"));
    assert!(after.contains("Paki read ang #src/"));
}

#[test]
fn clickable_dashboard_targets_follow_labels_and_preserve_the_draft() {
    use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let mut app = App::new("Alex".into(), None, None, false, false);
    app.insert_text("unsent", false);
    app.push_message(DisplayMessage::new(
        MessageRole::User,
        "Alex".into(),
        "earlier".into(),
    ));
    let mut term = Terminal::new(TestBackend::new(100, 32)).unwrap();
    for width in [100, 38, 53] {
        term.backend_mut().resize(width, 32);
        term.resize(Rect::new(0, 0, width, 32)).unwrap();
        for (name, expected) in [
            (
                if width == 38 { "Agents" } else { "Subagents" },
                Some(PickerKind::Agents),
            ),
            ("Tasks", Some(PickerKind::Tasks)),
            (if width == 38 { "Chat" } else { "Conversation" }, None),
            ("/help", Some(PickerKind::Commands)),
            ("/status", Some(PickerKind::Status)),
            ("/plugins", Some(PickerKind::Plugins)),
        ] {
            if width == 38 && matches!(name, "/status" | "/plugins") {
                continue;
            }
            term.draw(|f| draw(f, &mut app)).unwrap();
            let (row, column) = app
                .home_lines_snapshot
                .iter()
                .enumerate()
                .find_map(|(i, line)| {
                    line.split_once(name)
                        .map(|(prefix, _)| (i as u16, prefix.width() as u16))
                })
                .unwrap_or_else(|| panic!("missing {name} on {width} columns"));
            assert!(app.handle_mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE
            }));
            assert_eq!(app.picker.as_ref().map(|p| p.kind), expected);
            assert_eq!(app.input, "unsent");
            assert_eq!(app.messages.len(), 1);
            if name.starts_with('/') {
                app.picker = None;
            }
        }
    }
}

#[test]
fn footer_keeps_a_model_gutter_and_fits_wide_names() {
    let mut app = App::new("Alex".into(), None, None, false, false);
    app.settings["accessMode"] = "workspace".into();
    app.usage.total = 3500;
    let theme = resolve(&app.theme_name, &app.settings);
    for model in ["deepseek-free", "界面 🦊 主模型 with a very long name"] {
        app.model = model.into();
        for width in 1..=145 {
            let line = footer_line(&app, width, theme);
            assert!(line.width() <= width);
            if line.spans.len() > 1 {
                assert!(line.spans[line.spans.len() - 2].content.ends_with("  "));
            }
            if width == 53 && model == "deepseek-free" {
                let text = line.to_string();
                assert!(text.contains("Workspace · 3.5k tokens"));
                assert!(text.ends_with("  DeepSeek - Free"));
            }
        }
    }
}

#[test]
fn exollmai_authentication_is_masked_at_all_sizes() {
    use crate::terminal::exo_login::Login;
    use exoflow_sdk::providers::exollmai::{DiscoveryError, LOCAL};
    let mut app = App::new("Alex".into(), None, None, false, false);
    app.exo_login = Some(Login::new(LOCAL.into(), None));
    app.finish_discovery(Some(Err(DiscoveryError::Unauthorized)));
    app.exo_login.as_mut().unwrap().insert("test-secret-09");
    for (width, height) in [(1, 1), (26, 8), (38, 12), (53, 15), (82, 25)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let frame = terminal.draw(|f| draw(f, &mut app)).unwrap();
        let text = frame
            .buffer
            .content
            .iter()
            .map(|c| c.symbol())
            .collect::<String>();
        assert!(!text.contains("test-secret"));
        if width >= 26 {
            assert!(text.contains("API key") && text.contains("••••"));
            assert!(text.contains(LOCAL));
        }
        if width == 53 {
            capture("exollmai-login", frame.buffer);
        }
    }
}

#[test]
fn custom_key_prompt_shows_endpoint_and_encrypted_storage_without_echoing_key() {
    let mut app = App::new("Alex".into(), None, None, false, false);
    app.register_model("work chat https://team.invalid/v1/chat/completions coding tools");
    app.exo_login.as_mut().unwrap().insert("synthetic-secret");
    for (width, height) in [(26, 8), (38, 12), (53, 15)] {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        let frame = terminal.draw(|f| draw(f, &mut app)).unwrap();
        let text = frame
            .buffer
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(text.contains("Custom · API key"));
        assert!(text.contains("team.invalid") && text.contains("••••"));
        assert!(text.to_ascii_lowercase().contains("encrypted"));
        assert!(text.contains("Esc cancel"));
        assert!(!text.contains("synthetic-secret") && !text.contains("ExoLlmAI"));
        if width == 53 {
            capture("custom-login", frame.buffer);
        }
    }
}

#[test]
fn search_exollmai_models_on_a_narrow_terminal() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut app = App::new(
        "Alex".into(),
        Some("deepseek-free".into()),
        None,
        false,
        false,
    );
    app.cwd = PathBuf::from("exoFlow-rs");
    let profiles = [
        ("writer", "Writer"),
        ("code", "Code Studio"),
        ("lite", "Code Lite"),
        ("max", "Code Max"),
    ];
    app.open_discovered_models(
        profiles
            .into_iter()
            .map(|(id, label)| {
                serde_json::from_value(serde_json::json!({
            "name":format!("exollmai-{id}"),"model":format!("team/{id}"),"display_name":label,
            "protocol":"chat","endpoint":"https://catalog.invalid/v1/chat/completions"
        })).unwrap()
            })
            .collect(),
    );
    for c in "code".chars() {
        app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    for (w, h) in [(38, 22), (20, 10), (1, 1)] {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        let buf = terminal.draw(|f| draw(f, &mut app)).unwrap().buffer;
        if w == 38 {
            let text = buf.content.iter().map(|c| c.symbol()).collect::<String>();
            assert!(
                text.contains("Code Studio")
                    && text.contains("Code Lite")
                    && !text.contains("Writer")
            );
            assert!(text.contains("3 / 4"));
            capture("model-search", buf);
        }
    }
}

#[test]
fn thinking_menu_and_live_indicator_fit_mobile() {
    let mut app = App::new(
        "Alex".into(),
        Some("deepseek-free".into()),
        None,
        false,
        false,
    );
    app.cwd = PathBuf::from("exoFlow-rs");
    app.settings["thinking"] = serde_json::json!({"deepseek-free": true});
    app.refresh_model_label();
    app.submit("/thinking".into());
    let mut terminal = Terminal::new(TestBackend::new(38, 22)).unwrap();
    let buf = terminal.draw(|f| draw(f, &mut app)).unwrap().buffer;
    let text = buf.content.iter().map(|c| c.symbol()).collect::<String>();
    assert!(text.contains("Thinking") && text.contains("On") && text.contains("Off"));
    assert!(text.contains("Thinking on"));
    capture("thinking", buf);

    app.picker = None;
    app.usage.total = 3500;
    let theme = resolve(&app.theme_name, &app.settings);
    assert!(
        footer_line(&app, 38, theme)
            .to_string()
            .contains("Thinking on")
    );
    app.is_loading = true;
    app.working_since = Some(std::time::Instant::now());
    app.handle_chat_event(crate::terminal::ChatEvent::Status("Thinking".into()));
    let buf = terminal.draw(|f| draw(f, &mut app)).unwrap().buffer;
    let text = buf
        .content
        .iter()
        .take(app.last_composer_area.y as usize * 38)
        .map(|c| c.symbol())
        .collect::<String>();
    assert!(text.contains("Thinking"));
}

#[tokio::test]
async fn tree_result_uses_public_name_on_mobile() {
    use crate::terminal::ChatEvent;
    use exoflow_sdk::{ToolContext, tools::execute_report};
    let root = std::env::temp_dir().join(crate::terminal::session::create_id());
    let project = root.join("total");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("Cargo.toml"), "[package]\nname = \"total\"\n").unwrap();
    std::fs::write(project.join("src/main.rs"), "fn main() {}").unwrap();
    let mut context = ToolContext {
        cwd: Some(project.clone()),
        ..Default::default()
    };
    let report = execute_report(
        "tree-exocore",
        serde_json::json!({"path":".","depth":2}),
        Some(&mut context),
    )
    .await
    .unwrap();
    std::fs::remove_dir_all(root).unwrap();
    assert!(report.output.contains("main.rs"));
    let mut app = App::new(
        "Alex".into(),
        Some("deepseek-free".into()),
        None,
        false,
        false,
    );
    app.cwd = PathBuf::from("total");
    app.push_message(DisplayMessage::new(
        MessageRole::User,
        "Alex".into(),
        "Show me the project structure.".into(),
    ));
    let id = crate::terminal::events::tool_id();
    app.handle_chat_event(ChatEvent::ToolStarted {
        id,
        name: "tree".into(),
        command: None,
        path: Some(".".into()),
        shell_input: None,
    });
    let output = report
        .output
        .replace(project.to_string_lossy().as_ref(), ".");
    app.handle_chat_event(ChatEvent::ToolOutput {
        id,
        name: "tree".into(),
        content: format!("{}\n{output}", report.summary()),
        failed: report.failed(),
    });
    let group = app.activity.groups.values_mut().next().unwrap();
    group.open = true;
    group.calls[0].message.expanded = true;
    app.status.clear();
    for w in [38, 58] {
        let mut terminal = Terminal::new(TestBackend::new(w, 24)).unwrap();
        let buf = terminal.draw(|f| draw(f, &mut app)).unwrap().buffer;
        let text = buf.content.iter().map(|c| c.symbol()).collect::<String>();
        assert!(
            text.contains("Explored workspace") && text.contains("main.rs"),
            "{text}"
        );
        assert!(!text.contains("{\"tools\""));
        if w == 58 {
            capture("tool-tree", buf);
        }
    }
}

fn send_read(app: &mut App, id: u64, file: &str, output: &str) {
    use crate::terminal::ChatEvent;
    app.handle_chat_event(ChatEvent::ToolStarted {
        id,
        name: "read-exocore".into(),
        command: None,
        path: Some(file.into()),
        shell_input: None,
    });
    app.handle_chat_event(ChatEvent::ToolOutput {
        id,
        name: "read-exocore".into(),
        content: output.into(),
        failed: false,
    });
}

#[test]
#[ignore = "release benchmark, includes 10,000 tool events"]
fn conversation_benchmark() {
    use std::time::Instant;
    let sample = format!(
        "Completed · 2 ms\nfile: src/main.rs\n{}",
        "1 | fn main() {}\n".repeat(28)
    );
    for count in [1_000, 10_000] {
        let mut app = App::new(
            "Tester".into(),
            Some("deepseek-free".into()),
            None,
            false,
            false,
        );
        let mut terminal = Terminal::new(TestBackend::new(100, 32)).unwrap();
        let start = Instant::now();
        for n in 0..count {
            send_read(&mut app, n + 1, "src/main.rs", &sample);
        }
        let ingest = start.elapsed();
        let start = Instant::now();
        terminal.draw(|f| draw(f, &mut app)).unwrap();
        let cold = start.elapsed();
        assert_eq!(app.last_transcript_rows.len(), 1);
        assert_eq!(app.activity.groups.len(), 1);
        assert_eq!(
            app.activity.groups.values().next().unwrap().calls.len(),
            count as usize
        );
        let mut samples = Vec::new();
        for _ in 0..101 {
            let start = Instant::now();
            terminal.draw(|f| draw(f, &mut app)).unwrap();
            samples.push(start.elapsed().as_micros());
        }
        samples.sort();
        println!(
            "calls={count} bytes={} ingest_us={} first_frame_us={} median_us={} p95_us={} transcript_rows={}",
            sample.len(),
            ingest.as_micros(),
            cold.as_micros(),
            samples[50],
            samples[95],
            app.last_transcript_rows.len()
        );
    }
}
#[test]
fn compare_conversation_view() {
    let mut app = App::new(
        "Alex".into(),
        Some("deepseek-free".into()),
        None,
        false,
        false,
    );
    app.cwd = "exoFlow-rs".into();
    app.push_message(DisplayMessage::new(
        MessageRole::User,
        "Alex".into(),
        "Review how this project handles terminal input.".into(),
    ));
    app.push_message(DisplayMessage::new(
        MessageRole::Assistant,
        String::new(),
        "I’ll trace the input handler and its tests.".into(),
    ));
    for (i, file) in [
        "src/main.rs",
        "src/terminal/mod.rs",
        "src/terminal/render.rs",
    ]
    .iter()
    .enumerate()
    {
        let body = std::fs::read_to_string(file).unwrap();
        let text = body
            .lines()
            .take(12)
            .enumerate()
            .map(|(i, l)| format!("{} | {l}", i + 1))
            .collect::<Vec<_>>()
            .join("\n");
        send_read(
            &mut app,
            i as u64 + 1,
            file,
            &format!("Completed · 1 ms\nfile: {file} | lines 1–12\n{text}"),
        );
    }
    app.push_message(DisplayMessage::new(
        MessageRole::Assistant,
        String::new(),
        "The input handler routes mouse and keyboard events through the same conversation view."
            .into(),
    ));
    let mut terminal = Terminal::new(TestBackend::new(80, 32)).unwrap();
    capture(
        "conversation",
        terminal.draw(|f| draw(f, &mut app)).unwrap().buffer,
    );
}

mod conversation_tests {
    use super::*;
    use crate::terminal::{ChatEvent, activity::Item};
    use crossterm::event::{
        KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind as Mouse,
    };
    use serde_json::json;
    fn app() -> App {
        let mut app = App::new(
            "Alex".into(),
            Some("deepseek-free".into()),
            None,
            false,
            false,
        );
        app.cwd = "/project".into();
        app.theme_name = "exocore".into();
        app.settings["ui"] = json!({});
        app
    }
    fn draw_frame(app: &mut App, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        let frame = t.draw(|f| draw(f, app)).unwrap();
        frame.buffer.content.iter().map(|c| c.symbol()).collect()
    }
    fn point(app: &App, item: Item) -> u16 {
        app.last_transcript_area.y
            + app
                .activity
                .visible
                .iter()
                .position(|v| *v == Some(item))
                .unwrap() as u16
    }
    fn mouse(app: &mut App, kind: Mouse, x: u16, y: u16) -> bool {
        app.handle_mouse(MouseEvent {
            kind,
            column: x,
            row: y,
            modifiers: KeyModifiers::NONE,
        })
    }
    fn click(app: &mut App, item: Item, x: u16) {
        let y = point(app, item);
        mouse(app, Mouse::Down(MouseButton::Left), x, y);
        assert!(mouse(app, Mouse::Up(MouseButton::Left), x, y));
    }
    fn key(app: &mut App, code: KeyCode) -> bool {
        app.handle_key(KeyEvent::new(code, KeyModifiers::NONE))
    }
    fn start(app: &mut App, id: u64, cmd: &str) {
        app.handle_chat_event(ChatEvent::ToolStarted {
            id,
            name: "shell-exocore".into(),
            command: Some(cmd.into()),
            path: None,
            shell_input: None,
        });
    }
    fn done(app: &mut App, id: u64, content: &str, failed: bool) {
        app.handle_chat_event(ChatEvent::ToolOutput {
            id,
            name: "shell-exocore".into(),
            content: content.into(),
            failed,
        });
    }

    #[test]
    fn whole_row_nested_clicks_remember_children_and_do_not_run_tools() {
        let mut a = app();
        for n in 1..=20 {
            send_read(
                &mut a,
                n,
                "/project/src/議事.rs",
                &format!("log number {n}"),
            );
        }
        let t = draw_frame(&mut a, 60, 26);
        assert_eq!(a.last_transcript_rows.len(), 1);
        assert!(t.contains("▸ Read 20 files") && !t.contains("log number"));
        let parent = Item::parent(a.messages[0].id);
        click(&mut a, parent, 59);
        let t = draw_frame(&mut a, 60, 26);
        assert!(
            t.contains("▾ Read 20 files")
                && a.last_transcript_rows[1].plain_text == "Read src/議事.rs"
        );
        let first = Item {
            child: Some(0),
            ..parent
        };
        let second = Item {
            child: Some(1),
            ..parent
        };
        click(&mut a, first, 0);
        draw_frame(&mut a, 60, 26);
        click(&mut a, second, 36);
        let t = draw_frame(&mut a, 60, 26);
        assert!(t.contains("log number 1") && t.contains("log number 2"));
        click(&mut a, parent, 20);
        assert!(!draw_frame(&mut a, 60, 26).contains("log number"));
        click(&mut a, parent, 18);
        let t = draw_frame(&mut a, 60, 26);
        assert!(t.contains("log number 1") && t.contains("log number 2"));
        click(&mut a, first, 9);
        let t = draw_frame(&mut a, 60, 26);
        assert!(!t.contains("log number 1 ") && t.contains("log number 2"));
        assert_eq!(a.tools_succeeded, 20);
        assert!(a.history.is_empty() && a.events_rx.try_recv().is_err());
    }

    #[test]
    fn stable_invocations_survive_interleaving_and_transcript_boundaries() {
        let mut a = app();
        start(&mut a, 1, "cargo check");
        start(&mut a, 2, "cargo test");
        start(&mut a, 1, "duplicate");
        draw_frame(&mut a, 80, 35);
        let parent = Item::parent(a.messages[0].id);
        click(&mut a, parent, 50);
        draw_frame(&mut a, 80, 35);
        click(
            &mut a,
            Item {
                child: Some(0),
                ..parent
            },
            66,
        );
        a.handle_chat_event(ChatEvent::ShellOutput(1, "Checking crate".into()));
        a.handle_chat_event(ChatEvent::ShellOutput(1, " …".into()));
        done(&mut a, 2, "Failed · exit 101 · 72 ms\nerror E0001", true);
        done(&mut a, 2, "duplicate completion", false);
        let t = draw_frame(&mut a, 80, 35);
        assert!(
            t.contains("Checking crate") && t.contains("1 failed") && t.contains("Exit code 101")
        );
        a.handle_chat_event(ChatEvent::Narrative("One check failed.".into()));
        send_read(&mut a, 3, "src/main.rs", "content");
        done(&mut a, 1, "Completed · 0 ms\nfirst result", false);
        a.handle_chat_event(ChatEvent::ShellOutput(1, "too late".into()));
        for (id, label) in [
            (4, "Worker 1: read-exocore"),
            (5, "Worker 2: read-exocore"),
            (6, "MCP test.list"),
        ] {
            a.handle_chat_event(ChatEvent::ToolOutput {
                id,
                name: label.into(),
                content: "report".into(),
                failed: false,
            });
        }
        let t = draw_frame(&mut a, 80, 35);
        assert!(t.contains("first result") && !t.contains("too late"));
        assert_eq!(a.activity.groups.len(), 5);
        assert_eq!(a.activity.groups[&parent.group].calls.len(), 2);
        assert_eq!(a.tools_failed, 1);
        assert_eq!(a.tools_succeeded, 5);
        assert!(!t.contains("error E0001"));
        assert!(t.contains("• One check failed."));
    }

    #[test]
    fn scroll_resize_drag_and_stale_coordinates_cannot_open_the_wrong_item() {
        let mut a = app();
        a.push_message(DisplayMessage::new(
            MessageRole::Assistant,
            String::new(),
            "A long wrapped sentence. ".repeat(8),
        ));
        for n in 1..=100 {
            send_read(
                &mut a,
                n,
                &format!("src/file{n}.rs"),
                &format!("output {n}"),
            );
        }
        draw_frame(&mut a, 40, 21);
        let parent = Item::parent(a.messages[1].id);
        click(&mut a, parent, 39);
        draw_frame(&mut a, 40, 21);
        let y = a.last_transcript_area.bottom() - 1;
        mouse(&mut a, Mouse::Down(MouseButton::Left), 3, y);
        mouse(&mut a, Mouse::ScrollDown, 3, y);
        draw_frame(&mut a, 40, 21);
        mouse(&mut a, Mouse::Up(MouseButton::Left), 3, y);
        let target = a
            .activity
            .visible
            .iter()
            .flatten()
            .find(|v| v.child.is_some())
            .copied()
            .unwrap();
        let y = point(&a, target);
        mouse(&mut a, Mouse::Down(MouseButton::Left), 3, y);
        mouse(&mut a, Mouse::Drag(MouseButton::Left), 12, y);
        assert!(a.activity.press.is_none());
        a.transcript_drag_anchor = None;
        a.transcript_selection = None;
        mouse(&mut a, Mouse::Up(MouseButton::Left), 3, y);
        assert!(
            !a.activity.groups[&target.group]
                .calls
                .iter()
                .any(|c| c.message.expanded)
        );
        draw_frame(&mut a, 32, 18);
        let target = a
            .activity
            .visible
            .iter()
            .flatten()
            .find(|v| v.child.is_some())
            .copied()
            .unwrap();
        click(&mut a, target, 31);
        draw_frame(&mut a, 32, 18);
        assert!(
            a.activity.groups[&target.group].calls[target.child.unwrap()]
                .message
                .expanded
        );
        let y = point(&a, target);
        mouse(&mut a, Mouse::Down(MouseButton::Left), 5, y);
        a.push_info("new activity".into());
        mouse(&mut a, Mouse::Up(MouseButton::Left), 5, y);
        assert!(
            a.activity.groups[&target.group].calls[target.child.unwrap()]
                .message
                .expanded
        );
        assert!(key(&mut a, KeyCode::End));
        assert_eq!(a.transcript_scroll, 0);
    }

    #[test]
    fn restored_tool_history_is_inert_and_keyboard_focus_is_scoped() {
        let mut a = app();
        a.history = vec![
            json!({"role":"user","content":"check"}),
            json!({"role":"assistant","tool_calls":[{"id":"x","function":{"name":"shell-exocore","arguments":"{\"command\":\"cargo check\"}"}},{"id":"y","function":{"name":"read","arguments":{"filePath":"README.md"}}}]}),
            json!({"role":"tool","tool_call_id":"y","content":"docs"}),
            json!({"role":"tool","tool_call_id":"x","content":"Failed · exit 101 · 31 ms\nbuild stopped"}),
            json!({"role":"assistant","content":"Build failed."}),
        ];
        let original = a.history.clone();
        a.restore_transcript(None);
        a.input = "draft".into();
        a.cursor = a.input.len();
        assert!(draw_frame(&mut a, 80, 32).contains("2 tool calls · 1 failed"));
        for k in [KeyCode::F(6), KeyCode::Right, KeyCode::Tab, KeyCode::Enter] {
            assert!(key(&mut a, k));
        }
        assert!(draw_frame(&mut a, 80, 32).contains("build stopped"));
        assert!(key(&mut a, KeyCode::Down));
        assert!(a.handle_key(KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL)));
        let t = draw_frame(&mut a, 80, 32);
        assert!(t.contains("docs") && t.contains("build stopped"));
        assert!(key(&mut a, KeyCode::BackTab));
        assert!(!a.plan_mode);
        assert!(key(&mut a, KeyCode::Left));
        assert!(key(&mut a, KeyCode::Esc));
        assert!(key(&mut a, KeyCode::Left));
        assert_eq!(a.input, "draft");
        assert_eq!(a.cursor, 4);
        assert_eq!(a.history, original);
        assert_eq!((a.tools_succeeded, a.tools_failed), (0, 0));
    }

    #[test]
    fn streamed_prose_stays_visible_once_across_tool_and_error_transitions() {
        let mut a = app();
        a.is_loading = true;
        let intro = "I’ll inspect this workspace.";
        a.handle_chat_event(ChatEvent::Text(intro.into()));
        assert_eq!(draw_frame(&mut a, 80, 32).matches(intro).count(), 1);
        a.handle_chat_event(ChatEvent::Narrative(intro.into()));
        assert!(a.streaming.is_empty());
        assert_eq!(draw_frame(&mut a, 80, 32).matches(intro).count(), 1);
        send_read(&mut a, 1, "README.md", "Completed · 0 ms\nexample");
        a.handle_chat_event(ChatEvent::Text("One file was read.".into()));
        a.handle_chat_event(ChatEvent::Error("Network disconnected".into()));
        let t = draw_frame(&mut a, 80, 32);
        assert_eq!(t.matches(intro).count(), 1);
        assert_eq!(t.matches("One file was read.").count(), 1);
        assert!(t.contains("Read README.md") && t.contains("Network disconnected"));
        assert!(a.streaming.is_empty());
        assert_eq!(a.messages.len(), 4);
        assert_eq!(a.messages.last().unwrap().role, MessageRole::Error);
    }

    #[test]
    fn wheel_at_limit_and_streaming_keep_hit_targets_accurate() {
        let mut a = app();
        start(&mut a, 1, "D=/tmp/demo; cargo check --workspace | tee log");
        assert!(draw_frame(&mut a, 40, 23).contains("Running cargo check"));
        let item = Item::parent(a.messages[0].id);
        let row = point(&a, item);
        mouse(&mut a, Mouse::ScrollDown, 39, row);
        click(&mut a, item, 39);
        draw_frame(&mut a, 40, 23);
        let child = Item {
            child: Some(0),
            ..item
        };
        click(&mut a, child, 39);
        a.handle_chat_event(ChatEvent::ShellOutput(1, "first chunk".into()));
        assert!(draw_frame(&mut a, 40, 23).contains("first chunk"));
        done(&mut a, 1, "Completed · exit 0 · 23 ms\nFinal output", false);
        a.handle_chat_event(ChatEvent::Text("A note".into()));
        let t = draw_frame(&mut a, 40, 23);
        assert!(t.contains("Final output") && !t.contains("first chunk") && t.contains("• A note"));
        mouse(&mut a, Mouse::Down(MouseButton::Left), 39, row);
        a.handle_chat_event(ChatEvent::Text(" continued".into()));
        mouse(&mut a, Mouse::Up(MouseButton::Left), 39, row);
        assert!(a.activity.groups[&item.group].open);
        a.input = "/b".into();
        draw_frame(&mut a, 40, 23);
        assert!(a.activity.visible.is_empty());
        a.input.clear();
        assert!(draw_frame(&mut a, 40, 23).contains("Final output"));
    }

    #[test]
    fn preferences_and_legacy_cards_remain_independent_of_history() {
        let mut a = app();
        a.settings["ui"] = json!({"tools":{"group_consecutive":false,"collapsed_by_default":false,
            "show_command_preview":false,"show_duration":true,"mouse_interaction":false,
            "remember_expansion":false},"conversation":{"smooth_streaming":false}});
        for id in 1..=2 {
            start(&mut a, id, "echo hello");
            done(&mut a, id, "Completed · 20 ms\nresult", false);
        }
        a.handle_chat_event(ChatEvent::Text("partial narrative".into()));
        let t = draw_frame(&mut a, 60, 28);
        assert_eq!(a.activity.groups.len(), 2);
        assert!(t.contains("Ran command · 20 ms") && !t.contains("partial narrative"));
        let item = Item::parent(a.messages[1].id);
        let y = point(&a, item);
        assert!(!mouse(&mut a, Mouse::Down(MouseButton::Left), 1, y));
        assert!(!mouse(&mut a, Mouse::Up(MouseButton::Left), 1, y));
        for k in [
            KeyCode::F(6),
            KeyCode::Tab,
            KeyCode::Enter,
            KeyCode::Up,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Esc,
        ] {
            assert!(key(&mut a, k));
        }
        assert!(!a.activity.groups[&item.group].calls[0].message.expanded);
        a.handle_chat_event(ChatEvent::ClearStream);
        a.handle_chat_event(ChatEvent::OutputCard {
            name: "code".into(),
            content: "line\n".repeat(14),
            language: None,
            path: None,
        });
        assert!(a.handle_key(KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL)));
        assert!(a.show_full_outputs);
        assert!(a.activity.focus.is_none());
    }

    #[test]
    fn tool_snapshots_across_widths_themes_and_ascii() {
        let mut a = app();
        a.push_message(DisplayMessage::new(
            MessageRole::User,
            "Alex".into(),
            "Check the workspace build.".into(),
        ));
        a.push_message(DisplayMessage::new(
            MessageRole::Assistant,
            String::new(),
            "I’ll check the workspace and run the compiler.".into(),
        ));
        for (i, file) in [
            "Cargo.toml",
            "src/terminal/mod.rs",
            "src/terminal/render.rs",
        ]
        .iter()
        .enumerate()
        {
            send_read(&mut a, i as u64 + 1, file, "file details");
        }
        start(
            &mut a,
            4,
            "D=/tmp/exoflow; cargo check --workspace 2>&1 | tee \"$D/build.log\"",
        );
        done(
            &mut a,
            4,
            "Completed · exit 0 · 1420 ms\nChecking exoflow v0.1.0\nFinished dev profile in 1.42s",
            false,
        );
        a.push_message(DisplayMessage::new(
            MessageRole::Assistant,
            String::new(),
            "The workspace compiled successfully.".into(),
        ));
        let id = a.messages[2].id;
        let parent = Item::parent(id);
        draw_frame(&mut a, 80, 34);
        click(&mut a, parent, 20);
        draw_frame(&mut a, 80, 34);
        click(
            &mut a,
            Item {
                child: Some(3),
                ..parent
            },
            56,
        );
        for w in [32, 40, 60, 80, 100, 120] {
            let mut term = Terminal::new(TestBackend::new(w, 34)).unwrap();
            let frame = term.draw(|f| draw(f, &mut a)).unwrap();
            assert!(
                a.last_transcript_rows
                    .iter()
                    .all(|r| r.line.width() <= usize::from(w)),
                "width {w}"
            );
            assert_eq!(a.activity.positions.len(), 5);
            assert!(a.activity.groups[&id].calls[3].message.expanded);
            capture(&format!("conversation-{w}"), frame.buffer);
        }
        let at = point(&a, parent);
        let mut t = Terminal::new(TestBackend::new(120, 34)).unwrap();
        let original = t.draw(|f| draw(f, &mut a)).unwrap().buffer[(4, at)].fg;
        a.preview_theme("github-light");
        let new = t.draw(|f| draw(f, &mut a)).unwrap().buffer[(4, at)].fg;
        assert_ne!(original, new);
        a.settings["ui"]["tools"]["ascii"] = json!(true);
        assert!(draw_frame(&mut a, 80, 34).contains("v 4 tool calls"));
        assert!(a.activity.groups[&id].calls[3].message.expanded);
    }
    #[tokio::test]
    async fn expanded_created_html_follows_theme_resize_and_syntax_setting() {
        let mut a = app();
        let base = std::env::temp_dir().join(crate::terminal::session::create_id());
        std::fs::create_dir(&base).unwrap();
        let mut ctx = exoflow_sdk::ToolContext {
            cwd: Some(base.clone()),
            allow_file_writes: true,
            ..Default::default()
        };
        let path = "ExoShop/public/index.html";
        let html = r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <meta name="viewport" content="width=device-width, initial-scale=1.0">
  <title>ExoShop</title>
  <link rel="stylesheet" href="/style.css">
</head>
<body>
  <h1>ExoShop</h1>
  <script src="/script.js"></script>
</body>
</html>"#;
        let report = exoflow_sdk::tools::execute_report(
            "create-exocore",
            json!({"filePath": path, "content": html}),
            Some(&mut ctx),
        )
        .await;
        std::fs::remove_dir_all(base).unwrap();
        let report = report.unwrap();
        assert!(!report.failed());
        a.handle_chat_event(ChatEvent::ToolStarted {
            id: 1,
            name: "create-exocore".into(),
            command: None,
            path: Some(format!("/project/{path}")),
            shell_input: None,
        });
        a.handle_chat_event(ChatEvent::ToolOutput {
            id: 1,
            name: "create-exocore".into(),
            content: format!("{}\n{}", report.summary(), report.output),
            failed: false,
        });
        let parent = Item::parent(a.messages[0].id);
        draw_frame(&mut a, 80, 34);
        click(&mut a, parent, 30);
        draw_frame(&mut a, 80, 34);
        click(
            &mut a,
            Item {
                child: Some(0),
                ..parent
            },
            30,
        );
        for (w, name, syntax) in [
            (32, "exocore", true),
            (80, "exocore", true),
            (80, "github-light", true),
            (80, "github-light", false),
        ] {
            a.preview_theme(name);
            a.settings["ui"]["tools"]["syntax_highlighting"] = json!(syntax);
            let theme = crate::ui::theme::transcript(name, resolve(name, &a.settings));
            let mut term =
                Terminal::new(TestBackend::new(w, if w < 60 { 44 } else { 34 })).unwrap();
            let frame = term.draw(|f| draw(f, &mut a)).unwrap();
            let html_tag = frame
                .buffer
                .content
                .windows(5)
                .find(|cells| {
                    cells
                        .iter()
                        .map(|c| c.symbol())
                        .eq(["<", "h", "t", "m", "l"])
                })
                .expect("visible opening html tag");
            assert_eq!(
                html_tag[1].fg,
                Depth::detect().convert(if syntax { theme.accent } else { theme.text }),
                "{name}, {w} columns, syntax {syntax}"
            );
            if syntax {
                capture(&format!("syntax-{name}-{w}"), frame.buffer);
            }
        }
    }

    #[test]
    fn responsive_table_history() {
        let mut a = app();
        a.is_loading = true;
        let sample = "Project: SpriteCook Agent Skills\nLicense: MIT\nFolder: skills/\n\n<box-table-exocore title=\"Project structure\">\nSubsystem | Files | Description\n---|---:|---\nanim/ | 22 files | Animation engine, gaits, rigging, cloth and motion planning\napp/ | 5 files | Main app, debug mode and headless store\naudio/ | 8 files | Audio engine, looper, sequencer and streaming\n</box-table-exocore>\n\nSkill │ Description\n─────────────────\nspritecook-workflow-essentials │ Credits, downloads and manifests\nspritecook-generate-sprites/references/character-workflows.md │ Character creation and animation workflows";
        a.handle_chat_event(ChatEvent::Text(
            sample.split("audio/").next().unwrap().into(),
        ));
        assert!(draw_frame(&mut a, 80, 35).contains("╭"));
        a.handle_chat_event(ChatEvent::Narrative(sample.into()));
        a.is_loading = false;
        for w in [32, 40, 60, 80, 100, 120] {
            let mut term =
                Terminal::new(TestBackend::new(w, if w < 60 { 45 } else { 38 })).unwrap();
            let f = term.draw(|f| draw(f, &mut a)).unwrap();
            let text: String = a
                .last_transcript_rows
                .iter()
                .map(|r| r.plain_text.as_str())
                .collect();
            assert!(!text.contains("box-table-exocore"));
            assert_eq!(text.matches('╭').count(), 2);
            assert_eq!(text.matches("anim/").count(), 1);
            assert!(
                a.last_transcript_rows
                    .iter()
                    .all(|r| r.line.width() <= usize::from(w))
            );
            capture(&format!("table-{w}"), f.buffer);
        }
        a.settings["ui"]["tools"]["ascii"] = json!(true);
        assert!(draw_frame(&mut a, 80, 38).contains("+----"));
    }
}
