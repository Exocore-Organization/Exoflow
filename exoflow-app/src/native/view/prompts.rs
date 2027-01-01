//! Confirmation IDs come from the terminal. Never apply a response to a
//! different request or treat a general keypress as an authorization.
use super::*;
mod choices;

#[derive(Default)]
pub(super) struct Dialog {
    id: Option<u64>,
    kind: String,
    input: String,
    selected: usize,
    next_tab: Option<usize>,
    details: bool,
}

pub(super) fn open(state: &Value) -> bool {
    ["permission", "picker", "login"]
        .iter()
        .any(|k| state[*k].is_object())
}

pub(super) fn draw(app: &mut Native, ui: &mut Ui, c: Colors, screen: Rect) {
    let (kind, p) = ["login", "picker"]
        .into_iter()
        .find_map(|kind| {
            let value = &app.state[kind];
            value.is_object().then_some((kind, value))
        })
        .expect("prompt is open");
    let Some(id) = p["id"].as_u64() else {
        return;
    };
    let state = &mut app.view.dialog;
    let plugin_tab = TABS.iter().position(|(key, _)| *key == text(p, "kind"));
    if state.id != Some(id) || state.kind != kind {
        *state = Dialog {
            next_tab: None,
            details: false,
            id: Some(id),
            kind: kind.into(),
            input: text(p, "query").to_owned(),
            selected: p["selected"].as_u64().unwrap_or_default() as usize,
        };
    }
    if let Some(tab) = plugin_tab
        && let Some(expected) = state.next_tab
        && expected == tab
        && !app.busy
    {
        state.next_tab = None;
        state.selected = 0;
        if app.dispatch(json!({"op":"key","key":"right","id":id})) {
            // Disable input until the target tab's rows arrive.
            app.busy = true;
        }
    }
    let compact = kind != "picker";
    let browser = plugin_tab.is_some() || p["kind"] == "PluginAction";
    let width = screen.width().min(
        if browser
            || matches!(
                text(p, "kind"),
                "Theme" | "FullAccessConfirm" | "Access" | "Effort"
            )
        {
            480.
        } else {
            610.
        },
    );
    let max_h = if compact {
        410.
    } else if p["kind"] == "FullAccessConfirm" {
        300.
    } else if p["kind"] == "Access" {
        356.
    } else if p["kind"] == "Effort" {
        114. + 66. * rows(p, "items").len() as f32
    } else if browser {
        let controls = if plugin_tab.is_some() { 232. } else { 132. };
        (controls + rows(p, "items").len() as f32 * 50.).min(640.)
    } else {
        718.
    };
    let height = (screen.height() * 0.89).min(max_h);
    let mut area = Rect::from_center_size(screen.center(), vec2(width, height));
    if screen.width() < 650. {
        area = area.translate(vec2(0., screen.bottom() - area.bottom()));
    }
    let dismiss = panels::shade(ui, screen, area)
        || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let access = matches!(text(p, "kind"), "Access" | "FullAccessConfirm");
    ui.painter().rect_filled(
        area,
        26,
        if access {
            mix(c.base, c.surface, 0.65)
        } else {
            c.surface
        },
    );
    if access && screen.width() < 650. {
        ui.painter().rect_filled(
            Rect::from_center_size(area.center_top() + vec2(0., 10.), vec2(40., 4.)),
            3,
            mix(c.surface, c.muted, 0.4),
        );
    }
    let sheet = &mut child(ui, area.shrink2(vec2(14., 12.)), "prompt");
    let title = match (kind, text(p, "kind")) {
        ("login", "provider") => "Connect model",
        ("picker", "Effort") if app.state["effort"]["profile"] == true => "Agent effort",
        ("picker", "Effort") => "Reasoning effort",
        ("picker", "Access") => "Tool permissions",
        ("picker", "Theme") => "Terminal theme",
        ("picker", "PluginConfirm") => "Review plugin",
        ("picker", "FullAccessConfirm") => "Full access for this run?",
        ("picker", "Reset") => "Reset ExoFlow?",
        _ => text(p, "title"),
    };
    if app.busy {
        sheet.disable();
    }
    if panels::heading(sheet, c, title) || dismiss {
        let op = json!({"op":"close","id":id});
        if app.dispatch(op) {
            app.view.dialog = Dialog::default();
        }
        return;
    }
    sheet.push_id((kind, id), |ui| match kind {
        "login" => login(app, ui, p),
        _ => picker(app, ui, p, c),
    });
}

pub(super) fn approval_height(app: &Native, column: Rect) -> f32 {
    let p = &app.state["permission"];
    let open = app.view.dialog.id == p["id"].as_u64() && app.view.dialog.details;
    let h = if open { 410. } else { 158. };
    column
        .height()
        .min(h)
        .min((column.height() - 55.).max(100.))
}

/// The only approval surface is bound to the active authenticated request ID.
/// Render outside the disabled transcript, in the composer slot.
pub(super) fn approval(app: &mut Native, ui: &mut Ui, c: Colors, area: Rect) {
    let p = &app.state["permission"];
    let Some(id) = p["id"].as_u64() else { return };
    if app.view.dialog.id != Some(id) || app.view.dialog.kind != "permission" {
        app.view.dialog = Dialog {
            id: Some(id),
            kind: "permission".into(),
            ..Default::default()
        };
    }
    let preview = &p["preview"];
    let title = text(preview, "title");
    let target = text(preview, "target");
    let fallback = text(p, "text").lines().next().unwrap_or("Tool request");
    let rect = area.shrink(7.);
    ui.painter().rect(
        rect,
        18,
        c.surface,
        Stroke::new(1., c.border),
        egui::StrokeKind::Inside,
    );
    let mut region = child(ui, rect.shrink2(vec2(12., 8.)), "approval");
    if app.busy {
        region.disable();
    }
    let deny_key = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let (deny, allow) = region
        .push_id(id, |ui| {
            let mut body = ui.max_rect();
            body.max.y -= 47.;
            let mut view = child(ui, body, "review");
            ScrollArea::vertical()
                .id_salt(("action", id))
                .auto_shrink([false, false])
                .show(&mut view, |ui| {
                    ui.spacing_mut().item_spacing.y = 5.;
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(20.), Sense::hover());
                        icon(ui, r, "\u{e897}", 18., c.accent);
                        ui.add(
                            egui::Label::new(
                                RichText::new(if title.is_empty() { fallback } else { title })
                                    .font(bold(16.))
                                    .color(c.text),
                            )
                            .truncate(),
                        );
                    });
                    let command = rows(preview, "fields")
                        .iter()
                        .find(|entry| matches!(text(entry, "label"), "command" | "cmd"))
                        .map(|entry| text(entry, "value"))
                        .filter(|v| !v.is_empty());
                    let label = if let Some(cmd) = command {
                        cmd
                    } else if !target.is_empty() {
                        target
                    } else if !text(preview, "tool").is_empty() {
                        text(preview, "tool")
                    } else {
                        "ExoFlow needs your permission."
                    };
                    ui.add(
                        egui::Label::new(RichText::new(label).font(font(14.)).color(c.muted))
                            .truncate(),
                    );
                    if ui
                        .link(if app.view.dialog.details {
                            "Hide details"
                        } else {
                            "Review details"
                        })
                        .clicked()
                    {
                        app.view.dialog.details = !app.view.dialog.details;
                    }
                    if app.view.dialog.details {
                        let fields = rows(preview, "fields");
                        if fields.is_empty() {
                            ui.add(
                                egui::Label::new(RichText::new(text(p, "text")).monospace())
                                    .wrap()
                                    .selectable(true),
                            );
                        } else {
                            let lang = target
                                .rsplit_once('.')
                                .map(|(_, ext)| ext)
                                .unwrap_or("text");
                            for field in fields {
                                let name = text(field, "label");
                                ui.label(RichText::new(name).font(medium(13.)).color(c.muted));
                                let language = match name {
                                    "command" => "sh",
                                    "content" | "newString" | "oldString" => lang,
                                    _ => "text",
                                };
                                ui.add(
                                    egui::Label::new(formatted(
                                        text(field, "value"),
                                        Some(language),
                                        c,
                                    ))
                                    .wrap()
                                    .selectable(true),
                                );
                            }
                            if text(p, "text").ends_with('…')
                                || fields.iter().any(|f| text(f, "value").ends_with('…'))
                            {
                                ui.label(
                                    RichText::new("Preview truncated. Deny if unsure.")
                                        .color(c.error),
                                );
                            }
                        }
                    }
                });
            let mut controls = ui.max_rect();
            controls.min.y = controls.bottom() - 42.;
            let mut buttons = child(ui, controls, "actions");
            let mut deny = false;
            let mut allow = false;
            buttons.columns(2, |cols| {
                let w = cols[0].available_width().min(250.);
                deny = cols[0]
                    .add_sized([w, 40.], egui::Button::new("Deny").corner_radius(16))
                    .clicked();
                allow = cols[1]
                    .add_sized(
                        [w, 40.],
                        egui::Button::new(RichText::new("Allow once").color(c.on_accent))
                            .fill(c.accent)
                            .corner_radius(16),
                    )
                    .clicked();
            });
            (deny, allow)
        })
        .inner;
    if deny_key || deny || allow {
        app.dispatch(json!({"op":"permission","id":id,"allow":allow&&!deny&&!deny_key}));
    }
}

fn login(app: &mut Native, ui: &mut Ui, p: &Value) {
    ScrollArea::vertical()
        .id_salt("authenticate")
        .show(ui, |ui| {
            ui.label(text(p, "title"));
            let field = ui.add(
                TextEdit::singleline(&mut app.view.dialog.input)
                    .desired_width(ui.available_width())
                    .password(p["secret"] != false)
                    .char_limit(8192),
            );
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if !field.has_focus() && !field.lost_focus() {
                field.request_focus();
            }
            if (ui
                .button(if p["kind"] == "shell" {
                    "Send input"
                } else {
                    "Continue"
                })
                .clicked()
                || enter)
                && app.dispatch(json!({"op":"login","id":p["id"],"text":app.view.dialog.input}))
            {
                app.view.dialog.input.clear();
            }
        });
}

fn matches_query(items: &[Value], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    items
        .iter()
        .enumerate()
        .filter_map(|(i, value)| {
            let line = value.as_str()?;
            (query.is_empty() || line.to_lowercase().contains(&query)).then_some(i)
        })
        .collect()
}

// The runtime accepts one left/right key per reply. A direct tap on the
// opposite tab therefore needs one more step after the first acknowledgement.
const TABS: [(&str, &str); 4] = [
    ("Plugins", "Installed"),
    ("Market", "Marketplace"),
    ("Mcp", "MCP"),
    ("Skills", "Skills"),
];

fn plugin_tabs(ui: &mut Ui, c: Colors, tab: usize) -> Option<usize> {
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::hover());
    ui.painter().rect_filled(bar, 19, c.base);
    let mut result = None;
    let bar = bar.shrink(3.);
    let mut x = bar.left();
    let narrow = bar.width() < 320.;
    let widths = if narrow {
        [0.30, 0.27, 0.20, 0.23]
    } else {
        [0.27, 0.35, 0.18, 0.20]
    };
    for (i, (_, name)) in TABS.iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(x, bar.top()),
            vec2(bar.width() * widths[i], bar.height()),
        );
        x = r.right();
        if button(
            ui,
            r,
            name,
            if i == tab {
                mix(c.glass, c.accent, 0.16)
            } else {
                C::TRANSPARENT
            },
            C::TRANSPARENT,
            16,
        )
        .clicked()
        {
            result = Some(i);
        }
        let label = if narrow && i == 1 { "Market" } else { name };
        center_text(
            ui,
            r,
            label,
            medium(if narrow { 12. } else { 13. }),
            if tab == i { c.text } else { c.muted },
        );
    }
    result
}

fn plugin_search(ui: &mut Ui, c: Colors, input: &mut String) -> Response {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::hover());
    ui.painter().rect(
        r,
        20,
        c.base,
        Stroke::new(1., c.border),
        egui::StrokeKind::Inside,
    );
    icon(
        ui,
        Rect::from_center_size(r.left_center() + vec2(20., 0.), Vec2::splat(23.)),
        "\u{e8b6}",
        19.,
        c.muted,
    );
    if !input.is_empty()
        && icon_button(
            ui,
            Rect::from_center_size(r.right_center() - vec2(20., 0.), Vec2::splat(35.)),
            "Clear search",
            "\u{e5cd}",
            c.muted,
            C::TRANSPARENT,
            C::TRANSPARENT,
        )
        .clicked()
    {
        input.clear();
    }
    let mut field = child(ui, r.shrink2(vec2(38., 9.)), "search");
    field.add(
        TextEdit::singleline(input)
            .frame(Frame::NONE)
            .desired_width(field.available_width())
            .hint_text("Search plugins and skills")
            .char_limit(96),
    )
}

fn plugin_item(ui: &mut Ui, c: Colors, kind: &str, title: &str, selected: bool) -> Response {
    let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::click());
    row.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), title));
    let destructive = kind == "PluginAction" && title == "Uninstall";
    let fg = if destructive { c.error } else { c.text };
    let bg = if row.hovered() || row.has_focus() {
        mix(c.glass, c.accent, 0.15)
    } else if selected {
        mix(c.glass, c.accent, 0.07)
    } else {
        c.glass
    };
    ui.painter().rect_filled(rect, 15, bg);
    let glyph = match (kind, title) {
        ("Market", "Set up local catalog") => "\u{e8b8}",
        ("Market", _) => "\u{e8d1}",
        ("Mcp", "Add MCP server") | ("Skills", "Install or update skill") => "\u{e145}",
        ("Mcp", _) => "\u{e30a}",
        ("Skills", _) => "\u{e873}",
        ("PluginAction", "Check connection") => "\u{e8d7}",
        ("PluginAction", "Show tools") => "\u{e869}",
        ("PluginAction", "Uninstall") => "\u{e872}",
        ("PluginAction", "Disable") => "\u{e15b}",
        ("PluginAction", "Enable") => "\u{e5ca}",
        _ => "\u{e9f4}",
    };
    icon(
        ui,
        Rect::from_center_size(rect.left_center() + vec2(23., 0.), Vec2::splat(22.)),
        glyph,
        19.,
        if selected && !destructive {
            c.accent
        } else {
            fg
        },
    );
    line(
        ui,
        Rect::from_min_max(rect.min + vec2(43., 0.), rect.max - vec2(35., 0.)),
        title,
        medium(14.),
        fg,
    );
    if kind != "PluginAction" {
        icon(
            ui,
            Rect::from_center_size(rect.right_center() - vec2(20., 0.), Vec2::splat(20.)),
            "\u{e5cc}",
            18.,
            c.muted,
        );
    }
    row.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(title)
}

fn picker(app: &mut Native, ui: &mut Ui, p: &Value, c: Colors) {
    let kind = text(p, "kind");
    let question = kind == "Question";
    let items = rows(p, "items");
    let detail = text(p, "detail");
    if matches!(kind, "JobOutput" | "Inspect" | "Side") {
        ScrollArea::vertical()
            .id_salt("output")
            .stick_to_bottom(kind == "JobOutput")
            .show(ui, |ui| {
                for item in items {
                    ui.add(
                        egui::Label::new(
                            RichText::new(item.as_str().unwrap_or_default()).monospace(),
                        )
                        .wrap()
                        .selectable(true),
                    );
                }
            });
        return;
    }
    let search = p["searchable"] == true;
    if kind == "Theme" {
        if syntax::terminal_picker(ui, c, items, &mut app.view.dialog.selected) {
            app.dispatch(json!({"op":"pick","index":app.view.dialog.selected,"id":p["id"]}));
        }
        return;
    }
    let mut key = None;
    let tab = TABS.iter().position(|(key, _)| *key == kind);
    if let Some(tab) = tab {
        if let Some(target) = plugin_tabs(ui, c, tab) {
            let delta = (target + TABS.len() - tab) % TABS.len();
            key = match delta {
                0 => None,
                3 => Some("left"),
                _ => Some("right"),
            };
            app.view.dialog.next_tab = (delta == 2).then_some((tab + 1) % TABS.len());
        }
    } else if kind == "Status" {
        ui.horizontal(|ui| {
            for (label, glyph, code) in [
                ("Previous tab", "\u{e5cb}", "left"),
                ("Next tab", "\u{e5cc}", "right"),
            ] {
                if code == "right" {
                    ui.label("Status");
                }
                let (r, _) = ui.allocate_exact_size(Vec2::splat(38.), Sense::hover());
                if icon_button(ui, r, label, glyph, c.text, c.glass, c.border).clicked() {
                    key = Some(code);
                }
            }
        });
    }
    let mut custom = false;
    let mut focused = false;
    let dialog = &mut app.view.dialog;
    if search {
        let field = if tab.is_some() {
            plugin_search(ui, c, &mut dialog.input)
        } else {
            ui.add(
                TextEdit::singleline(&mut dialog.input)
                    .desired_width(ui.available_width())
                    .hint_text(if question { "Your answer" } else { "Search" })
                    .char_limit(if question { 16384 } else { 128 }),
            )
        };
        focused = field.has_focus();
        if field.changed() && !question {
            dialog.selected = 0;
        }
        let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if question && !dialog.input.trim().is_empty() {
            custom = enter || ui.button("Send custom answer").clicked();
        }
    }
    let values = matches_query(items, if question { "" } else { &dialog.input });
    let selected = p["selected"].as_u64().unwrap_or_default() as usize;
    if !values.contains(&dialog.selected) {
        dialog.selected = values.first().copied().unwrap_or(0);
    }
    let mut keyboard = false;
    if ui.is_enabled() {
        for (event, command) in [
            (egui::Key::ArrowLeft, "left"),
            (egui::Key::ArrowRight, "right"),
            (egui::Key::Tab, "tab"),
            (egui::Key::Space, "space"),
        ] {
            if !focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, event)) {
                key = Some(command);
            }
        }
        for (event, step) in [
            (egui::Key::ArrowDown, 1isize),
            (egui::Key::ArrowUp, -1isize),
        ] {
            if !values.is_empty() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, event)) {
                let position = values
                    .iter()
                    .position(|v| *v == dialog.selected)
                    .unwrap_or(0);
                let pos = (position as isize + step).rem_euclid(values.len() as isize) as usize;
                dialog.selected = values[pos];
                keyboard = true;
            }
        }
    }
    if tab.is_some() {
        if key == Some("tab") && selected != dialog.selected {
            // A Tab key sent to the runtime targets its own cursor. Never
            // toggle a different entry from the one highlighted here.
            key = None;
        }
        if matches!(key, Some("left" | "right")) {
            dialog.selected = 0;
        }
    }
    let mut choose = None;
    let mut more = false;
    let multi = p["multi"] == true;
    let mut submit = false;
    if !custom
        && kind != "FullAccessConfirm"
        && !app.busy
        && !values.is_empty()
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
    {
        choose = Some(dialog.selected);
    }
    if key == Some("space") && multi && !values.is_empty() {
        choose = Some(dialog.selected);
        key = None;
    }
    let available = ui.available_height() - if multi { 52. } else { 0. };
    ScrollArea::vertical()
        .id_salt(("picker",kind))
        .max_height(available.max(12.))
        .show(ui, |ui| {
            match kind {
                "FullAccessConfirm" => {
                    ui.label(RichText::new("Dangerous mode").font(bold(17.)).color(c.error));
                    ui.label("The agent can run commands, change files and use plugins or the network without asking. This applies until you change access or stop the engine.");
                }
                "Effort" if app.state["effort"]["profile"]==true => {
                    ui.label(RichText::new("Profiles guide how the agent plans and checks its work.").color(c.muted));
                }
                "PluginConfirm" | "JobStart" => { ui.label(text(p, "title")); }
                "Reset" => { ui.label("This permanently removes your conversations, username, preferences and local application data."); }
                "PluginAction" => {
                    // State comes from the available host actions. No claim
                    // about connectivity until a health check actually runs.
                    let status = match items.first().and_then(Value::as_str) {
                        Some("Disable") => Some("Enabled"),
                        Some("Enable") => Some("Disabled"),
                        _ => None,
                    };
                    if let Some(status)=status {
                        ui.label(RichText::new(status).color(c.muted));
                    }
                }
                _ => {}
            }
            if !detail.is_empty() {
                if kind=="Status" {ui.monospace(detail);} else {ui.label(detail);}
            }
            if tab.is_some() || kind=="PluginAction" {
                ui.spacing_mut().item_spacing.y=4.;
                if tab.is_some() && !values.is_empty() {
                    let count=values.len();
                    let entries=if count==1 {"entry"} else {"entries"};
                    ui.label(RichText::new(format!("{count} {entries}")).font(font(12.)).color(c.muted));
                }
            }
            if values.is_empty() && tab.is_some() {
                ui.vertical_centered(|ui|{
                    let(r,_)=ui.allocate_exact_size(Vec2::splat(38.),Sense::hover());
                    icon(ui,r,"\u{e9f4}",33.,c.accent);
                    ui.label(RichText::new(if dialog.input.is_empty(){"Nothing here yet"}else{"No matching plugins or skills"}).font(medium(14.)));
                });
            }else if values.is_empty() && !question {
                ui.label(RichText::new("No matching entries").color(c.muted));
            }
            if p["count"].as_u64().unwrap_or(0)>items.len() as u64 {
                ui.label(format!("Showing the first {} entries",items.len()));
                more=search && ui.button("Search all on terminal").clicked();
            }
            for &index in &values {
                let selected=if kind=="Status"{selected==index}else{dialog.selected==index};
                let value=items[index].as_str().unwrap_or_default();
                let response=if kind=="FullAccessConfirm" && index==1{
                    ui.add(egui::Button::new(RichText::new(value).font(medium(15.)).color(c.base))
                        .min_size(vec2(ui.available_width(),46.)).fill(c.error).corner_radius(20).wrap())
                }else if matches!(kind,"Access"|"Effort"){
                    let current=if kind=="Access" {
                        text(p,"title").split_once(" · ").map(|(_,m)|m)
                    }else{app.state["effort"]["selected"].as_str()};
                    let label=value.split(" · ").next().unwrap_or(value);
                    let active=current.map_or(p["selected"]==index,|m|label.eq_ignore_ascii_case(m));
                    choices::row(ui,c,kind,value,active,selected && (keyboard||dialog.selected!=p["selected"].as_u64().unwrap_or(0) as usize),app.state["effort"]["profile"]==true)
                }else if tab.is_some() || kind=="PluginAction" {
                    plugin_item(ui,c,kind,value,selected)
                } else {
                    let checked=rows(p,"checked").iter().any(|i|i.as_u64()==Some(index as u64));
                    let title=if multi{
                        let indicator=if checked{"✓"}else{"○"};
                        format!("{indicator}  {value}")
                    }else{
                        value.to_owned()
                    };
                    ui.add(
                        egui::Button::new(RichText::new(title).font(medium(14.)).color(if kind=="FullAccessConfirm" && index==1 {c.error}else{c.text}))
                        .min_size(vec2(ui.available_width(),44.)).wrap()
                        .fill(if selected {mix(c.surface,c.accent,0.22)} else {c.glass})
                        .corner_radius(14)
                    )
                };
                if selected && keyboard {response.scroll_to_me(Some(Align::Center));}
                if response.clicked(){choose=Some(index);}
            }
        });
    if multi {
        submit = ui.button("Submit answer").clicked();
    }
    let op = if custom {
        Some(json!({"op":"answer","text":dialog.input,"id":p["id"]}))
    } else if more {
        Some(json!({"op":"filter","text":dialog.input,"id":p["id"]}))
    } else if let Some(index) = choose {
        if kind == "ExoLocation"
            && items.get(index).and_then(Value::as_str) == Some("Hosted instance")
        {
            if app.dispatch(json!({"op":"close","id":p["id"]})) {
                app.view.page = Page::ExoLlmAI;
            }
            return;
        }
        dialog.selected = index;
        Some(json!({"op":"pick","index":index,"toggle":multi,"id":p["id"]}))
    } else {
        if submit {
            key = Some("enter");
        }
        key.map(|k| json!({"op":"key","key":k,"id":p["id"]}))
    };
    if let Some(action) = op {
        app.dispatch(action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_keeps_host_action_indices() {
        let items = json!(["alpha", "βeta", "βeta", "Gamma"]);
        let list = items.as_array().unwrap();
        assert_eq!(matches_query(list, " βETa "), [1, 2]);
        assert_eq!(matches_query(list, "x"), Vec::<usize>::new());
    }
}
