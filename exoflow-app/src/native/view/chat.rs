use super::*;
mod design;
pub(super) mod markdown;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Heights {
    reference: design::Reference,
    actions: Option<u64>,
    metrics: (u32, u32, bool, u64),
    rows: HashMap<u64, ((usize, usize, bool), f32)>,
    expanded: HashSet<(u64, Option<u64>)>,
    closed: HashSet<(u64, Option<u64>)>,
}

pub(super) fn copy_text(_ui: &Ui, value: &str, label: &str, notice: &mut String) {
    if value.is_empty() {
        *notice = "Nothing to copy yet.".into();
        return;
    }
    #[cfg(target_os = "android")]
    if !crate::native_android::copy_text(value) {
        *notice = "Clipboard unavailable.".into();
        return;
    }
    #[cfg(not(target_os = "android"))]
    _ui.ctx().copy_text(value.to_owned());
    *notice = format!("{label} copied");
}

#[derive(Clone, Copy)]
enum UserAction {
    Edit,
    Resend,
    Copy,
}

fn apply_action(app: &mut Native, ui: &Ui, action: UserAction, message: &str) {
    match action {
        UserAction::Copy => copy_text(ui, message, "Message", &mut app.view.notice),
        UserAction::Resend
            if message.len() > 65536
                || message
                    .split_whitespace()
                    .next()
                    .and_then(|word| word.strip_prefix('/'))
                    .is_some_and(|w| !w.contains('/')) =>
        {
            app.view.notice = "Use Edit to review the message before sending.".into();
        }
        UserAction::Resend => {
            // Send only the visible text, never attach an unrelated draft's files.
            app.dispatch(json!({"op":"prompt", "text":message}));
        }
        UserAction::Edit => {
            if !app.view.text.is_empty() || !app.view.attachments.is_empty() {
                app.view.notice = "Finish or clear the current draft before editing.".into();
                return;
            }
            app.view.text = message.to_owned();
            app.view.input_focus = true;
            app.view.suggestion_selected = 0;
            app.view.notice.clear();
        }
    }
}

fn user_bubble(
    ui: &mut Ui,
    c: Colors,
    s: &str,
    id: u64,
    actions: &mut Option<u64>,
) -> Option<UserAction> {
    let mut corners = egui::CornerRadius::same(20);
    if c.modern {
        corners.se = 7;
    } else {
        corners.sw = 7;
    }
    let mut selected = None;
    ui.with_layout(Layout::top_down(Align::Max), |ui| {
        let width = ui.available_width();
        let bubble = Frame::new()
            .fill(mix(c.glass, c.accent, 0.09))
            .corner_radius(corners)
            .inner_margin(egui::Margin::symmetric(16, 13))
            .show(ui, |ui| {
                ui.set_max_width((width - 78.).max(1.));
                ui.add(
                    egui::Label::new(RichText::new(s).font(font(c.size)).color(c.text))
                        .selectable(true)
                        .wrap()
                        .halign(Align::Min),
                );
            })
            .response
            .rect;
        let r = Rect::from_center_size(bubble.left_bottom() + vec2(-22., -22.), Vec2::splat(40.));
        if button(ui, r, "Message actions", C::TRANSPARENT, C::TRANSPARENT, 20)
            .on_hover_text("Message actions")
            .clicked()
        {
            *actions = (*actions != Some(id)).then_some(id);
        }
        for x in [-6., 0., 6.] {
            ui.painter().circle_filled(
                r.center() + vec2(x, 0.),
                1.8,
                if *actions == Some(id) {
                    c.accent
                } else {
                    c.muted
                },
            );
        }
        if *actions == Some(id) {
            let w = (width / 3.).min(88.);
            let (row, _) = ui.allocate_exact_size(vec2(3. * w, 40.), Sense::hover());
            for (i, (label, action)) in [
                ("Edit", UserAction::Edit),
                ("Copy", UserAction::Copy),
                ("Resend", UserAction::Resend),
            ]
            .into_iter()
            .enumerate()
            {
                let r = Rect::from_min_size(
                    row.min + vec2(i as f32 * w + 2., 0.),
                    vec2((w - 4.).max(1.), row.height()),
                );
                if button(ui, r, label, c.surface, c.border, 13).clicked() {
                    selected = Some(action);
                    *actions = None;
                }
                center_text(ui, r, label, medium(14.), c.text);
            }
        }
    });
    selected
}

fn activity(state: &Value) -> &str {
    if state["paused"] == true {
        return "Paused";
    }
    if prompts::open(state) {
        return "Waiting for you";
    }
    let status = text(state, "status");
    if let Some(group) = rows(state, "messages")
        .iter()
        .rev()
        .find(|m| m["running"] == true && m["role"] == "tool")
    {
        return if !status.is_empty() && status != "Waiting for model" {
            status
        } else if !text(group, "title").is_empty() {
            text(group, "title")
        } else {
            "Using tools"
        };
    }
    if !text(state, "stream").is_empty() {
        return "Writing a reply…";
    }
    match status {
        "" | "Waiting for model" => "Thinking…",
        _ => status,
    }
}

fn detail(ui: &mut Ui, message: &Value, c: Colors) {
    let outline = matches!(c.shell, 2 | 4);
    let fill = match c.shell {
        1 => C::TRANSPARENT,
        3 => mix(c.base, c.accent, 0.1),
        4 => c.surface,
        _ => c.surface,
    };
    Frame::new()
        .fill(fill)
        .stroke(if outline {
            Stroke::new(1., c.border)
        } else {
            Stroke::NONE
        })
        .corner_radius(if c.shell == 5 { 2 } else { 12 })
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(cmd) = message["command"].as_str().filter(|v| !v.is_empty()) {
                let text = format!("$ {cmd}");
                ui.add(
                    egui::Label::new(formatted(&text, Some("shell"), c))
                        .wrap()
                        .selectable(true),
                );
            }
            if let Some(path) = message["path"].as_str().filter(|v| !v.is_empty()) {
                ui.label(RichText::new(path).color(c.muted));
            }
            let text = text(message, "text");
            if !text.is_empty() && !message["command"].as_str().unwrap_or_default().is_empty() {
                ui.separator();
            }
            let language = message["language"].as_str().unwrap_or("text");
            let mut chunks = text.split_inclusive('\n').peekable();
            let mut chunk = String::new();
            while chunks.peek().is_some() {
                chunk.clear();
                for line in chunks.by_ref().take(96) {
                    chunk.push_str(line);
                    if chunk.len() > 8192 {
                        break;
                    }
                }
                ui.add(
                    egui::Label::new(formatted(chunk.trim_end_matches('\n'), Some(language), c))
                        .wrap()
                        .selectable(true),
                );
            }
        });
}

fn disclosure(
    ui: &mut Ui,
    title: &str,
    open: bool,
    running: bool,
    failed: bool,
    c: Colors,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), title));
    let color = if failed {
        c.error
    } else if running || resp.hovered() || resp.has_focus() {
        c.accent
    } else {
        c.muted
    };
    ui.painter().rect_filled(
        r,
        12,
        if open || resp.hovered() {
            c.glass
        } else {
            C::TRANSPARENT
        },
    );
    let glyph = Rect::from_center_size(pos2(r.right() - 16., r.center().y), Vec2::splat(20.));
    icon(
        ui,
        glyph,
        if open { "\u{e5cf}" } else { "\u{e5cc}" },
        19.,
        color,
    );
    let mut label = left_pad(r, 6.);
    label.max.x = glyph.left() - 3.;
    line(ui, label, title, font(14.), color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}
fn thought(ui: &mut Ui, cache: &mut Heights, m: &Value, id: u64, c: Colors) {
    let live = m["running"] == true;
    let signaled = m["signaled"] == true;
    let duration = match m["ms"].as_u64() {
        None => String::new(),
        Some(ms) if ms < 1000 => format!("{ms} ms"),
        Some(ms) => format!("{:.1} s", ms as f64 / 1000.),
    };
    let title = if live {
        "Thinking…".to_owned()
    } else if duration.is_empty() {
        "Thinking · interrupted".to_owned()
    } else if signaled {
        format!("Thought · {duration}")
    } else {
        format!("Thinking · {duration} response time")
    };
    let key = (id, None);
    let mut open = cache.expanded.contains(&key);
    let top = ui.cursor().top();
    let x = ui.cursor().left() + 12.;
    ui.indent("thought", |ui| {
        if disclosure(ui, &title, open, live, m["outcome"] == "Request failed", c) {
            open = !open;
            if open {
                cache.expanded.insert(key);
            } else {
                cache.expanded.remove(&key);
            }
        }
        if open {
            let summary = text(m, "text");
            let more = (id, Some(0));
            let full = cache.expanded.contains(&more);
            let cut = summary.char_indices().nth(240).map(|(i, _)| i);
            if !summary.is_empty() {
                let visible = match cut {
                    Some(i) if !full => format!("{}…", &summary[..i]),
                    _ => summary.to_owned(),
                };
                ui.add(
                    egui::Label::new(RichText::new(visible).color(c.muted))
                        .wrap()
                        .selectable(true),
                );
                if cut.is_some()
                    && ui
                        .link(if full { "Show less" } else { "Show all" })
                        .clicked()
                {
                    if full {
                        cache.expanded.remove(&more);
                    } else {
                        cache.expanded.insert(more);
                    }
                }
            }
            ui.label(
                RichText::new(format!("{} · {}", text(m, "title"), text(m, "outcome")))
                    .font(font(13.))
                    .color(c.muted),
            );
            if !live && !duration.is_empty() {
                let what = if signaled {
                    "Model signaled thinking"
                } else {
                    "No separate reasoning signal"
                };
                ui.label(
                    RichText::new(format!(
                        "{what}. Time to first output includes network delay."
                    ))
                    .font(font(12.))
                    .color(c.muted),
                );
            }
        }
    });
    let painter = ui.painter();
    let color = if live { c.accent } else { c.muted };
    for i in -1..=1 {
        painter.circle_filled(pos2(x + i as f32 * 5., top + 19.), 1.65, color);
    }
    if open {
        painter.line_segment(
            [pos2(x, top + 32.), pos2(x, ui.cursor().top() - 4.)],
            (1., c.muted.gamma_multiply(0.35)),
        );
    }
}

fn tool(
    ui: &mut Ui,
    cache: &mut Heights,
    message: &Value,
    key: (u64, Option<u64>),
    collapse: bool,
    c: Colors,
) {
    let running = message["running"] == true;
    let default_open = !running && !collapse;
    let mut open = cache.expanded.contains(&key) || default_open && !cache.closed.contains(&key);
    let title = message["title"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("Tool result");
    let failed = message["failed"] == true || message["failed"].as_u64().is_some_and(|n| n > 0);
    if disclosure(ui, title, open, running, failed, c) {
        open = !open;
        if open {
            cache.closed.remove(&key);
            cache.expanded.insert(key);
        } else {
            cache.expanded.remove(&key);
            cache.closed.insert(key);
        }
    }
    if open {
        let calls = rows(message, "calls");
        if key.1.is_some() || calls.is_empty() {
            detail(ui, message, c);
        } else {
            ui.indent("children", |ui| {
                if let Some(count) = message["count"]
                    .as_u64()
                    .filter(|n| *n > calls.len() as u64)
                {
                    ui.label(
                        RichText::new(format!("Latest {} of {count} calls", calls.len()))
                            .color(c.muted),
                    );
                }
                for (i, call) in calls.iter().enumerate() {
                    let id = call["id"].as_u64().unwrap_or(i as u64);
                    ui.push_id(id, |ui| {
                        tool(ui, cache, call, (key.0, Some(id)), collapse, c)
                    });
                }
            });
        }
    }
}

pub(super) fn transcript(app: &mut Native, ui: &mut Ui, c: Colors) {
    let state = app.state;
    let messages = rows(state, "messages");
    let cache = &mut app.view.heights;
    let paused = state["paused"] == true;
    let mut action = None;
    let mut open_notebook = false;
    let mut card_actions = cards::Actions::default();
    let area = ui.available_rect_before_wrap();
    let (height, change_pause) = app.view.pet.dock(
        ui,
        c,
        area,
        (state["running"] == true).then(|| activity(state)),
        state["thinking"] == true,
        paused,
        app.view.started,
    );
    let mut scroll = child(
        ui,
        section(area, 0., area.height() - height),
        "transcript body",
    );
    let ui = &mut scroll;
    let mut open_queue = false;
    ScrollArea::vertical()
        .id_salt(("conversation", text(state, "session")))
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .content_margin(egui::Margin::symmetric(18, 14))
        .show_viewport(ui, |ui, viewport| {
            ui.spacing_mut().item_spacing.y = 0.;
            let metrics = (
                ui.available_width() as u32,
                c.size.to_bits(),
                c.dark,
                c.syntax,
            );
            if cache.metrics != metrics || cache.rows.len() > messages.len() + 256 {
                cache.metrics = metrics;
                cache.rows.clear();
            }
            if cache.expanded.len() + cache.closed.len() > 1024 {
                let ids: HashSet<_> = messages.iter().filter_map(|v| v["id"].as_u64()).collect();
                cache.closed.retain(|(k, _)| ids.contains(k));
                cache.expanded.retain(|(k, _)| ids.contains(k));
            }
            let origin = ui.cursor().top();
            let mut group_end = 0;
            let mut folded = false;
            for (idx, msg) in messages.iter().enumerate() {
                let id = msg["id"].as_u64().unwrap_or(idx as u64);
                let role = text(msg, "role");
                if matches!(role, "info" | "error") {
                    continue;
                }
                if idx >= group_end && role == "thinking" {
                    let steps = &messages[idx..];
                    let n = steps
                        .iter()
                        .take_while(|m| matches!(text(m, "role"), "thinking" | "tool"))
                        .count();
                    group_end = idx + n;
                    folded = false;
                    if n > 1 && steps[..n].iter().any(|m| m["role"] == "tool") {
                        let steps = &steps[..n];
                        let count: u64 = steps
                            .iter()
                            .filter(|m| m["role"] == "tool")
                            .map(|m| m["count"].as_u64().unwrap_or(1))
                            .sum();
                        let failed = steps.iter().any(|m| {
                            m["failed"] == true
                                || m["failed"].as_u64().unwrap_or(0) > 0
                                || m["outcome"] == "Request failed"
                        });
                        let live = steps.iter().any(|m| m["running"] == true);
                        let key = (id, Some(u64::MAX));
                        folded = cache.closed.contains(&key);
                        let mut title = format!(
                            "Thinking · {count} tool call{}",
                            if count == 1 { "" } else { "s" }
                        );
                        if failed {
                            title.push_str(" · failed");
                        }
                        if disclosure(ui, &title, !folded, live, failed, c) {
                            folded = !folded;
                            if folded {
                                cache.closed.insert(key);
                            } else {
                                cache.closed.remove(&key);
                            }
                        }
                    }
                }
                if idx < group_end && folded {
                    continue;
                }
                let revision = (
                    text(msg, "text").len(),
                    rows(msg, "calls").len(),
                    msg["running"] == true,
                );
                let top = ui.cursor().top() - origin;
                if let Some(&(rev, height)) = cache.rows.get(&id)
                    && rev == revision
                    && !revision.2
                    && (top + height < viewport.top() - 300. || top > viewport.bottom() + 300.)
                {
                    ui.add_space(height);
                    continue;
                }
                ui.push_id((text(state, "session"), id), |ui| {
                    ui.spacing_mut().item_spacing.y = 5.;
                    if role == "thinking" {
                        thought(ui, cache, msg, id, c);
                    } else if role == "compact" {
                        cards::report(ui, c, msg);
                    } else if role == "tool" {
                        tool(
                            ui,
                            cache,
                            msg,
                            (id, None),
                            state["mobileUi"]["collapseStepsWhenDone"] != false,
                            c,
                        );
                    } else {
                        let message = text(msg, "text");
                        if role == "user" {
                            let message = design::visible(message);
                            let previous = cache.actions;
                            if let Some(choice) =
                                user_bubble(ui, c, message, id, &mut cache.actions)
                            {
                                action = Some((choice, message, id));
                            }
                            if let Some(other) = previous
                                && previous != cache.actions
                            {
                                cache.rows.remove(&other);
                            }
                            return;
                        }
                        if role == "assistant"
                            && design::preview(
                                ui,
                                message,
                                c,
                                &mut app.view.pet,
                                &mut app.view.notice,
                            )
                        {
                            return;
                        }
                        markdown::render(
                            ui,
                            c,
                            message,
                            &mut app.view.notice,
                            &mut card_actions,
                            false,
                        );
                        if role == "assistant" && !message.is_empty() {
                            let suggest = msg["notebook"] == true
                                && messages
                                    .get(idx + 1)
                                    .is_none_or(|next| text(next, "role") != "tool");
                            ui.horizontal_wrapped(|ui| {
                                let (r, _) =
                                    ui.allocate_exact_size(Vec2::splat(34.), Sense::hover());
                                if icon_button(
                                    ui,
                                    r,
                                    "Copy response",
                                    "\u{e14d}",
                                    c.muted,
                                    C::TRANSPARENT,
                                    C::TRANSPARENT,
                                )
                                .clicked()
                                {
                                    copy_text(ui, message, "Response", &mut app.view.notice);
                                }
                                if !suggest {
                                    open_notebook |= app.view.notebook.offer(
                                        ui,
                                        c,
                                        message,
                                        false,
                                        &mut app.view.notice,
                                    );
                                }
                            });
                            if suggest {
                                open_notebook |= app.view.notebook.offer(
                                    ui,
                                    c,
                                    message,
                                    true,
                                    &mut app.view.notice,
                                );
                            }
                        }
                    }
                });
                ui.add_space(if matches!(role, "thinking" | "tool") {
                    5.
                } else {
                    14.
                });
                cache
                    .rows
                    .insert(id, (revision, ui.cursor().top() - origin - top));
            }
            let stream = text(state, "stream");
            if !stream.is_empty() {
                ui.push_id("stream", |ui| {
                    if design::streaming(stream) {
                        ui.label("Drawing your pet…");
                        return;
                    }
                    markdown::render(ui, c, stream, &mut app.view.notice, &mut card_actions, true)
                });
            }
            let queued = state["queued"].as_u64().unwrap_or_default();
            if queued > 0 && ui.button(format!("{queued} queued")).clicked() {
                open_queue = true;
            }
        });
    if open_notebook {
        app.view.page = Page::Notebook;
    }
    if let Some(detail) = card_actions.copy {
        copy_text(ui, &detail, "Detail", &mut app.view.notice);
    }
    if let Some(draft) = card_actions.draft {
        if draft.len() <= 65536 {
            apply_action(app, ui, UserAction::Edit, &draft);
        } else {
            app.view.notice = "Shorten the answers to fit a message.".into();
        }
    }
    if let Some((choice, message, id)) = action {
        if matches!(choice, UserAction::Edit) {
            if app.state["running"] == true {
                app.view.notice = "Stop the running turn before editing.".into();
                return;
            }
            if app.view.text.is_empty() && app.view.attachments.is_empty() {
                app.view.editing = Some(id);
            }
        }
        apply_action(app, ui, choice, message);
    }
    if change_pause {
        app.dispatch(json!({"op":if paused{"resume"}else{"pause"}}));
    }
    if open_queue {
        command(app, "/queue");
    }
}

fn submit(app: &mut Native) {
    let prompt = app.view.text.trim();
    if app.view.editing.is_some() && (prompt.starts_with('/') || app.state["running"] == true) {
        app.view.notice = "Edit a text message while the agent is idle.".into();
        return;
    }
    if !app.view.attachments.is_empty() && prompt.starts_with('/') {
        app.view.notice = "Remove attachments before running a slash command.".into();
        return;
    }
    let generated;
    let prompt = if design::active(prompt) {
        let desc = prompt[4..].trim();
        if desc.is_empty() {
            app.view.notice = "Describe your pet after /pet. Use + to add a reference.".into();
            return;
        }
        generated = design::prompt(desc, &app.view.heights.reference.pixels);
        generated.as_str()
    } else {
        prompt
    };
    if matches!(
        prompt,
        "/theme" | "/syntax" | "/memory" | "/devices" | "/settings" | "/usage"
    ) {
        let local = std::mem::take(&mut app.view.text);
        command(app, local.trim());
        app.view.suggestion_selected = 0;
        return;
    }
    if prompt.is_empty() && app.view.attachments.is_empty() {
        return;
    }
    if prompt.len() > 65536 {
        app.view.notice = "Shorten the prompt to fit 64 KiB.".into();
        return;
    }
    let mut request = json!({"op":"prompt","text":prompt,"files":app.view.attachments});
    if let Some(id) = app.view.editing {
        request["op"] = json!("edit_prompt");
        request["message"] = json!(id);
        request["session"] = app.state["session"].clone();
    }
    if app.dispatch(request) {
        app.view.editing = None;
        app.view.attachments.clear();
        app.view.heights.reference = Default::default();
        app.view.text.clear();
        app.view.input_focus = true;
        app.view.suggestion_selected = 0;
    }
}

fn suggestions(
    app: &mut Native,
    ui: &mut Ui,
    c: Colors,
    above: Rect,
    enter: bool,
    tab: bool,
) -> bool {
    let input = &app.view.text;
    let offset = input.trim_end_matches(|c: char| !c.is_whitespace()).len();
    let token = &input[offset..];
    if !token.starts_with(['/', '@', '#']) {
        return false;
    }
    let needle = token.to_ascii_lowercase();
    let mut items: Vec<String> = match token.chars().next().unwrap_or_default() {
        '/' => rows(app.state, "commands")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .chain([
                "/pet  Describe your companion".into(),
                "/syntax".into(),
                "/memory".into(),
                "/devices".into(),
            ])
            .collect(),
        '@' => rows(app.state, "mcpNames")
            .iter()
            .filter_map(Value::as_str)
            .map(|name| format!("@{name}"))
            .collect(),
        '#' => rows(app.state, "files")
            .iter()
            .filter(|f| f["dir"] == true)
            .filter_map(|f| f["path"].as_str())
            .map(|p| format!("#{p}"))
            .chain(["#.".to_owned()])
            .collect(),
        _ => vec![],
    };
    items.retain(|s| s.to_ascii_lowercase().starts_with(&needle));
    if items.is_empty() {
        return false;
    }
    let rows = items.len().min((above.height() / 36.) as usize).min(6);
    if rows == 0 {
        return false;
    }
    let new_selection = ui.input_mut(|i| {
        if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
            Some((app.view.suggestion_selected + items.len() - 1) % items.len())
        } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
            Some((app.view.suggestion_selected + 1) % items.len())
        } else {
            None
        }
    });
    let selected = new_selection
        .unwrap_or(app.view.suggestion_selected)
        .min(items.len() - 1);
    let start = (selected + 1).saturating_sub(rows);
    app.view.suggestion_selected = selected;
    let r = section(above, above.height() - rows as f32 * 36., rows as f32 * 36.);
    let mut choice = None;
    let list = child(ui, r, "completions");
    list.painter().rect_filled(r, 14, c.surface);
    for (n, title) in items.iter().enumerate().skip(start).take(rows) {
        let row = section(r, ((n - start) * 36) as f32, 36.);
        let response = button(
            &list,
            row,
            title,
            if n == selected {
                mix(c.surface, c.accent, 0.22)
            } else {
                C::TRANSPARENT
            },
            C::TRANSPARENT,
            12,
        );
        line(
            &list,
            row.shrink2(vec2(10., 0.)),
            title,
            medium(14.),
            c.text,
        );
        if response.clicked() {
            choice = Some(n);
        }
    }
    let name = |s: &str| {
        if s.starts_with('#') && s.contains(char::is_whitespace) {
            format!("#\"{}\"", &s[1..])
        } else if s.starts_with(['@', '#']) {
            s.to_owned()
        } else {
            s.split_whitespace().next().unwrap_or_default().to_owned()
        }
    };
    if choice.is_some()
        || tab
        || enter && !items.iter().any(|s| name(s).eq_ignore_ascii_case(input))
    {
        let replacement = name(&items[choice.unwrap_or(selected)]);
        app.view
            .text
            .replace_range(offset..input.len(), &format!("{replacement} "));
        app.view.input_focus = true;
        app.view.suggestion_selected = 0;
        return true;
    }
    false
}

pub(super) fn compose(app: &mut Native, ui: &mut Ui, c: Colors, area: Rect) {
    let enabled = ui.is_enabled();
    let mut composer = area.shrink2(vec2(8., 8.));
    if app.view.editing.is_some() {
        let strip = section(composer, 0., 34.);
        let cancel = Rect::from_min_max(strip.right_top() - vec2(72., 0.), strip.max);
        let label = Rect::from_min_max(strip.min, strip.max - vec2(75., 0.));
        line(
            ui,
            label,
            "Edit · replaces later replies",
            medium(13.),
            c.accent,
        );
        if button(ui, cancel, "Cancel edit", c.glass, c.border, 15).clicked() {
            app.view.editing = None;
            app.view.text.clear();
            app.view.attachments.clear();
            return;
        }
        center_text(ui, cancel, "Cancel", medium(13.), c.text);
        composer.min.y += 36.;
    }
    if !app.view.attachments.is_empty() {
        let rect = section(composer, 0., 38.);
        let mut target = None;
        ScrollArea::horizontal()
            .id_salt("files")
            .show(&mut child(ui, rect, "file-list"), |ui| {
                ui.horizontal(|ui| {
                    for (i, file) in app.view.attachments.iter().enumerate() {
                        if ui.button(format!("{}  ×", file)).clicked() {
                            target = Some(i);
                        }
                    }
                });
            });
        if let Some(i) = target {
            app.view.attachments.remove(i);
        }
        composer.min.y += 41.;
    }
    ui.painter().rect(
        composer,
        28,
        c.glass,
        Stroke::new(1., mix(c.base, c.text, 0.36)),
        egui::StrokeKind::Inside,
    );
    let radius = (composer.height() - 12.).clamp(20., 40.);
    let button_width = radius / 2. + 7.;
    let right = Rect::from_center_size(
        pos2(composer.right() - button_width, composer.center().y),
        Vec2::splat(radius),
    );
    let left = Rect::from_center_size(
        pos2(composer.left() + button_width, composer.center().y),
        Vec2::splat(radius),
    );
    let pet_mode = design::active(&app.view.text);
    if !pet_mode && enabled {
        app.view.heights.reference = Default::default();
    }
    if pet_mode && !app.view.heights.reference.pixels.is_empty() {
        let resp = button(ui, left, "Remove image", c.surface, c.border, 14)
            .on_hover_text("Remove reference");
        design::thumbnail(ui, left, c, &app.view.heights.reference.pixels);
        if resp.clicked() {
            app.view.heights.reference = Default::default();
        }
    } else {
        let clicked = icon_button(
            ui,
            left,
            if pet_mode {
                "Add reference image"
            } else {
                "Attach files and options"
            },
            if pet_mode { "\u{e3f4}" } else { "\u{e145}" },
            c.text,
            mix(c.glass, c.text, 0.07),
            C::TRANSPARENT,
        )
        .clicked();
        if pet_mode && enabled {
            design::reference(ui, app, clicked);
        } else if clicked {
            app.view.page = Page::Options;
        }
    }
    let mut end = right.left();
    let compact = composer.width() < 540.;
    if compact {
        let toggle = right.translate(vec2(-radius - 4., 0.));
        let open = app.view.shortcuts_open;
        if icon_button(
            ui,
            toggle,
            "Toggle shortcuts",
            if open { "\u{e5cc}" } else { "\u{e5cb}" },
            c.text,
            c.glass,
            C::TRANSPARENT,
        )
        .clicked()
        {
            app.view.shortcuts_open = !open;
            app.view.input_focus = true;
        }
        end = toggle.left();
    }
    if !compact || app.view.shortcuts_open {
        let effort = &app.state["effort"];
        let show_effort = !rows(effort, "levels").is_empty() && end - left.right() >= 151.;
        if !compact && !pet_mode && composer.width() >= if show_effort { 360. } else { 280. } {
            let clip = right.translate(vec2(-radius - 4., 0.));
            if icon_button(
                ui,
                clip,
                "Attach workspace files",
                "\u{e226}",
                c.text,
                mix(c.glass, c.text, 0.07),
                C::TRANSPARENT,
            )
            .clicked()
            {
                app.view.page = Page::Workspace;
            }
            end = clip.left();
        }
        if show_effort {
            let label = match text(effort, "selected") {
                "low" => "Low",
                "medium" => "Medium",
                "high" => "High",
                "xhigh" => "XHigh",
                "max" => "Max",
                _ => "Effort",
            };
            let r = Rect::from_center_size(pos2(end - 37., composer.center().y), vec2(66., 34.));
            let response = button(
                ui,
                r,
                "Reasoning effort",
                mix(c.glass, c.text, 0.06),
                c.border,
                17,
            );
            center_text(ui, r, label, medium(12.), c.text);
            let help = if effort["profile"] == true {
                "Effort · agent behavior profile"
            } else {
                "Model reasoning effort"
            };
            if response.on_hover_text(help).clicked() {
                command(app, "/effort");
            }
            end = r.left();
        }
        // Budget from the remaining space so adding the pet never moves Effort or Send.
        let available = end - left.right() - 17.;
        if available >= radius + 4. + if compact { 30. } else { 78. } {
            let width = if available >= 280. { 116. } else { radius };
            let pet = Rect::from_center_size(
                pos2(end - 4. - width / 2., composer.center().y),
                vec2(width, radius),
            );
            if app.view.pet.shortcut(ui, pet, c) {
                app.view.from_settings = false;
                app.view.page = Page::Pets;
            }
            end = pet.left();
        }
    }
    let r = Rect::from_min_max(
        pos2(left.right() + 10., composer.top() + 5.),
        pos2(end - 7., composer.bottom() - 5.),
    );
    if !r.is_positive() {
        return;
    }
    let input_id = ui.make_persistent_id(("composer", text(app.state, "session")));
    let focused = enabled && ui.memory(|m| m.has_focus(input_id));
    let enter = !cfg!(target_os = "android")
        && focused
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
    let tab = focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab));
    let reserve = Rect::from_min_max(
        pos2(area.left() + 16., ui.clip_rect().top() + 70.),
        pos2(area.right() - 16., area.top()),
    );
    let complete = enabled && suggestions(app, ui, c, reserve, enter, tab);
    let input = &mut app.view.text;
    let wants_focus = app.view.input_focus && enabled;
    let hint: String = if r.width() < 126. {
        if app.view.started.is_some() {
            "Queue…"
        } else {
            "Ask…"
        }
        .into()
    } else if app.view.started.is_some() {
        "Queue a follow-up".into()
    } else if app.state["plan"] == true {
        "Ask in Plan mode".into()
    } else if alerts::narrative(app.state) {
        "Reply to ExoFlow".into()
    } else {
        "Ask ExoFlow".into()
    };
    let editor = TextEdit::multiline(input)
        .id(input_id)
        .desired_width(r.width())
        .desired_rows(1)
        .hint_text(hint)
        .font(font(16.))
        .frame(Frame::NONE)
        .return_key(egui::KeyboardShortcut::new(
            if cfg!(target_os = "android") {
                egui::Modifiers::NONE
            } else {
                egui::Modifiers::SHIFT
            },
            egui::Key::Enter,
        ));
    let mut field = child(ui, r, "editor");
    let mut out = ScrollArea::vertical()
        .id_salt("field")
        .auto_shrink([false, true])
        .show(&mut field, |ui| {
            ui.add_space(if app.view.input_height <= 48. {
                12.
            } else {
                4.
            });
            editor.show(ui)
        })
        .inner;
    if wants_focus {
        out.response.request_focus();
        let end = egui::text::CCursor::new(input.chars().count());
        out.state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(end)));
        out.state.store(ui.ctx(), input_id);
        app.view.input_focus = false;
    }
    app.view.input_height = (out.galley.size().y + 18.).clamp(48., 126.);
    if out.response.changed() {
        ui.ctx().request_repaint();
        app.view.suggestion_selected = 0;
    }
    let stop =
        app.state["running"] == true && input.trim().is_empty() && app.view.attachments.is_empty();
    let send = if stop {
        icon_button(
            ui,
            right,
            "Stop",
            "\u{e047}",
            c.base,
            c.text,
            C::TRANSPARENT,
        )
    } else {
        icon_button(
            ui,
            right,
            if app.state["running"] == true {
                "Queue"
            } else {
                "Send"
            },
            "\u{e5d8}",
            if c.modern { c.on_accent } else { c.base },
            if c.modern { c.accent } else { c.text },
            C::TRANSPARENT,
        )
    };
    // Keyboard activation (including IME-generated Space/Enter) is not a tap.
    let tapped = if cfg!(target_os = "android") {
        send.clicked_by(egui::PointerButton::Primary)
    } else {
        send.clicked()
    };
    if stop && tapped {
        app.dispatch(json!({"op":"cancel"}));
    } else if !complete && (enter || tapped) {
        submit(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_tracks_live_tool_and_model_phases() {
        let mut state = json!({"status":"Testing", "messages":[{"role":"tool","running":true}]});
        assert_eq!(activity(&state), "Testing");
        state["messages"][0]["running"] = json!(false);
        state["status"] = json!("Waiting for model");
        assert_eq!(activity(&state), "Thinking…");
        state["stream"] = json!("draft");
        assert_eq!(activity(&state), "Writing a reply…");
        state["permission"] = json!({"id": 2});
        assert_eq!(activity(&state), "Waiting for you");
        state["paused"] = json!(true);
        assert_eq!(activity(&state), "Paused");
    }

    #[test]
    fn edit_creates_a_draft_and_resend_never_includes_unrelated_files() {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(Default::default(), |ui| {
            let mut view = View::default();
            let mut app = Native {
                state: &Value::Null,
                view: &mut view,
                action: None,
                busy: false,
            };
            apply_action(&mut app, ui, UserAction::Edit, "hello");
            assert!(app.action.is_none());
            assert!(app.view.input_focus);
            assert_eq!(app.view.text, "hello");
            app.view.attachments.push("private.txt".to_owned());
            apply_action(&mut app, ui, UserAction::Edit, "new");
            assert_eq!(app.view.text, "hello");
            apply_action(&mut app, ui, UserAction::Resend, "/reset");
            assert!(app.action.is_none());
            apply_action(&mut app, ui, UserAction::Resend, "new");
            assert_eq!(app.action, Some(json!({"op":"prompt","text":"new"})));
            assert_eq!(app.view.text, "hello");
            assert_eq!(app.view.attachments, ["private.txt"]);
        });
    }

    #[test]
    fn message_actions_open_by_pointer_and_edit_without_dispatch() {
        let ctx = egui::Context::default();
        install(&ctx);
        let state = json!({"messages":[{"id":1,"role":"user","text":"Hello"}]});
        let mut view = View::default();
        let mut render = |events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(360., 480.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let mut app = Native {
                        state: &state,
                        view: &mut view,
                        action: None,
                        busy: false,
                    };
                    let c = Colors::load(ui, &state);
                    c.apply(ui);
                    transcript(&mut app, ui, c);
                    assert!(app.action.is_none());
                },
            )
        };
        let mut frame = render(vec![]);
        for label in ["dots", "Edit"] {
            let pos = frame
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Circle(dot) if label == "dots" && dot.radius == 1.8 => {
                        Some(dot.center)
                    }
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.pos + t.galley.size() / 2.)
                    }
                    _ => None,
                })
                .expect("message action visible");
            assert!(pos.x > 0. && pos.x < 360.);
            for pressed in [true, false] {
                frame = render(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
        }
        assert_eq!(view.text, "Hello");
        assert!(view.input_focus);
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn code_button_copies_only_the_selected_block_and_excludes_alerts() {
        let ctx = egui::Context::default();
        install(&ctx);
        let state = json!({"messages":[
            {"id":1,"role":"info","text":"internal-info"},
            {"id":2,"role":"assistant","text":"Example\n```rust\nfn main() {}\n```\nAnd\n```js\nconst n = 4;\n```"},
            {"id":3,"role":"error","text":"internal-error"}
        ]});
        let mut view = View::default();
        let mut render = |events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(320., 610.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let mut app = Native {
                        state: &state,
                        view: &mut view,
                        action: None,
                        busy: false,
                    };
                    let c = Colors::load(ui, &state);
                    c.apply(ui);
                    transcript(&mut app, ui, c);
                    assert!(app.action.is_none());
                },
            )
        };
        let _ = render(vec![]);
        let frame = render(vec![]);
        let buttons: Vec<_> = frame
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::Text(t) = &shape.shape {
                    assert!(!t.galley.text().contains("internal-"));
                    if t.galley.text() == "Copy code" {
                        return Some(t.pos + t.galley.size() / 2.);
                    }
                }
                None
            })
            .collect();
        assert_eq!(buttons.len(), 2);
        let pos = buttons[1];
        for pressed in [true, false] {
            let frame = render(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
            let copies = frame
                .platform_output
                .commands
                .iter()
                .filter_map(|command| match command {
                    egui::OutputCommand::CopyText(s) => Some(s.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            if pressed {
                assert!(copies.is_empty());
            } else {
                assert_eq!(copies, ["const n = 4;\n"]);
            }
        }
    }
}
