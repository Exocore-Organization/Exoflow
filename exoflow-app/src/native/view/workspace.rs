//! Browse only the one directory returned by the runtime. Visiting a directory
//! is distinct from changing the agent's workspace, which starts a new chat.
use super::*;

#[derive(Default)]
pub(super) struct Workspace {
    root: String,
    draft: String,
    editing: bool,
    focus_project: bool,
    query: String,
    pending: Option<(String, String)>,
    last_removed: String,
    dismissed: bool,
}

impl Workspace {
    pub(super) fn cancel_remove(&mut self) -> bool {
        self.pending.take().is_some()
    }
}

fn name(path: &str) -> &str {
    path.rsplit(['/', '\\'])
        .next()
        .filter(|v| !v.is_empty())
        .unwrap_or(path)
}

fn parent(folder: &str) -> &str {
    folder.rsplit_once(['/', '\\']).map_or("", |(dir, _)| dir)
}

fn list(app: &mut Native, folder: &str) {
    if app.dispatch(json!({"op":"list","path":folder})) {
        app.view.workspace.query.clear();
        app.view.workspace.cancel_remove();
    }
}

fn row(ui: &mut Ui, height: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover())
        .0
}

fn header(app: &mut Native, ui: &mut Ui, c: Colors, overlay: bool) {
    let r = row(ui, 48.);
    let close = Rect::from_center_size(r.right_center() - vec2(21., 0.), Vec2::splat(42.));
    let refresh = close.translate(vec2(-46., 0.));
    line(
        ui,
        Rect::from_min_max(r.min, refresh.left_bottom()),
        "Workspace",
        bold(22.),
        c.text,
    );
    if icon_button(
        ui,
        refresh,
        "Refresh files",
        "\u{e5d5}",
        c.text,
        C::TRANSPARENT,
        C::TRANSPARENT,
    )
    .clicked()
    {
        app.dispatch(json!({"op":"list","path":text(app.state,"folder")}));
    }
    if icon_button(
        ui,
        close,
        "Close workspace",
        "\u{e5cd}",
        c.text,
        c.glass,
        c.border,
    )
    .clicked()
    {
        app.view.workspace.cancel_remove();
        if overlay {
            app.view.page = Page::Chat;
        } else {
            app.view.sidebar_hidden = true;
        }
    }
}

fn project(app: &mut Native, ui: &mut Ui, c: Colors) {
    let root = text(app.state, "workspace");
    let ws = &mut app.view.workspace;
    if ws.root != root {
        *ws = Workspace {
            root: root.to_owned(),
            ..Default::default()
        };
    }
    let r = row(ui, 68.);
    let response = button(
        ui,
        r,
        "Change project",
        mix(c.surface, c.accent, 0.055),
        if ws.editing { c.accent } else { c.border },
        16,
    );
    let folder = Rect::from_center_size(r.left_center() + vec2(29., 0.), Vec2::splat(38.));
    ui.painter()
        .rect_filled(folder, 12, mix(c.surface, c.accent, 0.12));
    icon(
        ui,
        folder,
        "\u{e2c8}",
        21.,
        if c.dark { c.accent } else { c.text },
    );
    let label = Rect::from_min_max(r.min + vec2(58., 0.), r.max - vec2(38., 0.));
    line(
        ui,
        section(label, 10., 24.),
        name(root),
        medium(16.),
        c.text,
    );
    line(ui, section(label, 35., 21.), root, font(12.), c.muted);
    icon(
        ui,
        Rect::from_center_size(r.right_center() - vec2(21., 0.), Vec2::splat(24.)),
        if ws.editing { "\u{e5ce}" } else { "\u{e3c9}" },
        18.,
        c.muted,
    );
    if response.on_hover_text(root).clicked() {
        ws.cancel_remove();
        ws.draft = root.into();
        ws.editing = !ws.editing;
        ws.focus_project = ws.editing;
    }
    if !ws.editing {
        return;
    }
    ui.add_space(8.);
    ui.label(
        RichText::new("Switching projects starts a new chat.")
            .font(font(13.))
            .color(c.muted),
    );
    ui.add_space(5.);
    let field = ui.add(
        TextEdit::singleline(&mut ws.draft)
            .frame(
                Frame::new()
                    .fill(c.glass)
                    .corner_radius(13)
                    .inner_margin(10),
            )
            .hint_text("Project folder")
            .desired_width(ui.available_width()),
    );
    if std::mem::take(&mut ws.focus_project) {
        field.request_focus();
        field.scroll_to_me(Some(Align::Center));
    }
    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    ui.add_space(5.);
    let r = row(ui, 42.);
    let mut cancel = r;
    cancel.max.x = r.center().x - 3.;
    let open = cancel.translate(vec2(cancel.width() + 6., 0.));
    if button(ui, cancel, "Cancel", C::TRANSPARENT, c.border, 20).clicked() {
        ws.editing = false;
    }
    center_text(ui, cancel, "Cancel", medium(14.), c.text);
    let path = ws.draft.trim();
    let ready = !app.busy && !path.is_empty() && path != root;
    let clicked = button(
        ui,
        open,
        "Open project",
        if ready { c.accent } else { c.glass },
        C::TRANSPARENT,
        20,
    )
    .clicked();
    center_text(
        ui,
        open,
        "Open",
        medium(14.),
        if ready { c.on_accent } else { c.muted },
    );
    if ready && (clicked || enter) {
        let op = json!({"op":"workspace","path":path});
        app.dispatch(op);
    }
}

// The runtime sends relative paths using its own operating system's separator.
// Preserve each original prefix instead of rebuilding a path on the client.
fn breadcrumbs(app: &mut Native, ui: &mut Ui, c: Colors, folder: &str) {
    if folder.is_empty() {
        return;
    }
    let r = row(ui, 42.);
    let up = Rect::from_min_size(r.min, Vec2::splat(42.));
    if icon_button(
        ui,
        up,
        "Parent folder",
        "\u{e5c4}",
        c.text,
        C::TRANSPARENT,
        C::TRANSPARENT,
    )
    .clicked()
    {
        list(app, parent(folder));
    }
    let mut trail = child(ui, left_pad(r, 43.), "trail");
    ScrollArea::horizontal()
        .id_salt(("trail", folder))
        .stick_to_right(true)
        .show(&mut trail, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                let ends = folder.match_indices(['/', '\\']).map(|(i, _)| i);
                for end in std::iter::once(0)
                    .chain(ends)
                    .chain(std::iter::once(folder.len()))
                {
                    let path = &folder[..end];
                    let label = if path.is_empty() { "Root" } else { name(path) };
                    let current = end == folder.len();
                    let (rect, response) = ui.allocate_exact_size(
                        vec2(
                            ui.painter()
                                .layout_no_wrap(label.into(), medium(13.), c.text)
                                .size()
                                .x
                                .clamp(30., 115.)
                                + 12.,
                            40.,
                        ),
                        if current {
                            Sense::hover()
                        } else {
                            Sense::click()
                        },
                    );
                    if !current {
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label)
                        });
                        if response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            list(app, path);
                        }
                    }
                    line(
                        ui,
                        rect.shrink2(vec2(6., 0.)),
                        label,
                        medium(13.),
                        if current { c.text } else { c.muted },
                    );
                    if !current {
                        let (chevron, _) = ui.allocate_exact_size(vec2(16., 40.), Sense::hover());
                        icon(ui, chevron, "\u{e5cc}", 16., c.muted);
                    }
                }
            });
        });
}

fn filter(app: &mut Native, ui: &mut Ui, c: Colors) {
    let r = row(ui, 44.);
    let diff = Rect::from_min_size(r.right_top() - vec2(60., 0.), vec2(60., 44.));
    if button(ui, diff, "View diff", c.surface, c.border, 14).clicked() {
        command(app, "/diff");
    }
    center_text(ui, diff, "Diff", medium(14.), c.text);
    let search = Rect::from_min_max(r.min, diff.left_bottom() - vec2(6., 0.));
    ui.painter().rect_filled(search, 14, c.glass);
    let query = &mut app.view.workspace.query;
    let lens = Rect::from_center_size(search.left_center() + vec2(19., 0.), Vec2::splat(22.));
    icon(ui, lens, "\u{e8b6}", 20., c.muted);
    let mut field = left_pad(search, 34.);
    if !query.is_empty() {
        let clear = Rect::from_min_size(search.right_top() - vec2(36., 0.), vec2(36., 44.));
        if button(
            ui,
            clear,
            "Clear file search",
            C::TRANSPARENT,
            C::TRANSPARENT,
            16,
        )
        .clicked()
        {
            query.clear();
        }
        icon(ui, clear, "\u{e5cd}", 17., c.muted);
        field.max.x = clear.left();
    } else {
        field.max.x -= 10.;
    }
    field.min.y += 10.;
    let mut input = child(ui, field, "search");
    input.add(
        TextEdit::singleline(query)
            .font(font(14.))
            .frame(Frame::NONE)
            .hint_text("Filter files")
            .char_limit(128)
            .desired_width(input.available_width()),
    );
}

fn attach(app: &mut Native, path: &str) {
    let files = &mut app.view.attachments;
    if let Some(index) = files.iter().position(|v| v == path) {
        files.remove(index);
        app.view.notice.clear();
    } else if files.len() >= 5 {
        app.view.notice = "You can attach up to five files.".into();
    } else {
        files.push(path.into());
        app.view.notice.clear();
        app.view.page = Page::Chat;
        app.view.input_focus = true;
    }
}

fn editable(state: &Value) -> bool {
    state["plan"] != true
        && state["access"] != "Read only"
        && state["running"] != true
        && state["queued"].as_u64().unwrap_or(0) == 0
}

fn removal(app: &mut Native, ui: &mut Ui, c: Colors) -> bool {
    let ws = &mut app.view.workspace;
    let removed = &app.state["removedFile"];
    let token = text(removed, "token");
    if ws.last_removed != token {
        ws.last_removed = token.to_owned();
        ws.dismissed = false;
        if !token.is_empty() {
            // Detach only once a successful move has been reported by the host.
            app.view.attachments.retain(|p| p != text(removed, "path"));
        }
    }
    if let Some((path, stamp)) = &ws.pending {
        if !editable(app.state)
            || !rows(app.state, "files")
                .iter()
                .any(|v| text(v, "path") == path && text(v, "stamp") == stamp)
        {
            ws.cancel_remove();
            app.view.notice = "The file or workspace changed. Refresh and review it again.".into();
            return false;
        }
        let mut cancel = false;
        let mut confirmed = false;
        let explanation = "This moves the file out of your project. You can undo the latest move during this session.";
        Frame::new()
            .fill(c.surface)
            .stroke(Stroke::new(1., c.border))
            .inner_margin(12)
            .corner_radius(14)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 8.;
                ui.label(
                    RichText::new("Move file to trash?")
                        .font(bold(16.))
                        .color(c.text),
                );
                ui.add(
                    egui::Label::new(RichText::new(path).font(medium(14.)).color(c.error)).wrap(),
                );
                ui.label(RichText::new(explanation).font(font(13.)).color(c.muted));
                ui.horizontal_wrapped(|ui| {
                    cancel = ui
                        .add(
                            egui::Button::new("Cancel")
                                .min_size(vec2(66., 40.))
                                .corner_radius(14),
                        )
                        .clicked();
                    confirmed = ui
                        .add(
                            egui::Button::new(RichText::new("Move to trash").color(c.error))
                                .min_size(vec2(95., 40.))
                                .corner_radius(14),
                        )
                        .clicked();
                });
            });
        if confirmed {
            let msg = json!({"op":"trash_file","confirmed":true,"path":path,"stamp":stamp,
                "workspace":text(app.state,"workspace"),"session":text(app.state,"session")});
            if app.dispatch(msg) {
                app.view.workspace.cancel_remove();
            }
        } else if cancel {
            ws.cancel_remove();
        }
        return true;
    }
    if !token.is_empty() && !ws.dismissed {
        let r = row(ui, 44.);
        let close = Rect::from_center_size(r.right_center() - vec2(19., 0.), Vec2::splat(38.));
        let undo = Rect::from_min_size(close.left_top() - vec2(59., 0.), vec2(58., 38.));
        let label = Rect::from_min_max(r.min, undo.left_bottom());
        line(
            ui,
            label,
            &format!("Trashed {}", name(text(removed, "path"))),
            font(13.),
            c.muted,
        );
        if icon_button(
            ui,
            close,
            "Dismiss trash notice",
            "\u{e5cd}",
            c.muted,
            C::TRANSPARENT,
            C::TRANSPARENT,
        )
        .clicked()
        {
            ws.dismissed = true;
        }
        if button(ui, undo, "Undo removal", c.glass, C::TRANSPARENT, 14).clicked() {
            app.dispatch(json!({"op":"undo_trash","token":token,"workspace":text(app.state,"workspace"),"session":text(app.state,"session")}));
        }
        center_text(ui, undo, "Undo", medium(14.), c.accent);
    }
    false
}

fn entries(app: &mut Native, ui: &mut Ui, c: Colors) {
    let folder = text(app.state, "folder");
    breadcrumbs(app, ui, c, folder);
    ui.add_space(8.);
    if removal(app, ui, c) {
        return;
    }
    filter(app, ui, c);
    ui.add_space(10.);
    let query = app.view.workspace.query.trim().to_lowercase();
    let files = rows(app.state, "files");
    let filtered: Vec<_> = files
        .iter()
        .filter(|f| query.is_empty() || name(text(f, "path")).to_lowercase().contains(&query))
        .collect();
    let status = row(ui, 30.);
    let mut label = status.shrink2(vec2(4., 0.));
    let mode = if app.state["plan"] == true {
        "Plan"
    } else {
        "Agent"
    };
    if status.width() >= 220. {
        let tag = Rect::from_min_size(label.right_top() - vec2(54., -3.), vec2(54., 24.));
        ui.painter()
            .rect_filled(tag, 9, mix(c.base, c.accent, 0.13));
        center_text(ui, tag, mode, medium(12.), c.text);
        label.max.x = tag.left() - 4.;
    }
    let count = filtered.len();
    let selected = app.view.attachments.len();
    let items = if count == 1 { "item" } else { "items" };
    let title = if selected > 0 {
        format!("{count} {items}  ·  {selected}/5 attached")
    } else {
        format!("{count} {items}")
    };
    line(ui, label, &title, medium(13.), c.muted);
    if filtered.is_empty() {
        if !app.view.workspace.editing {
            empty(app, ui, c, folder, !query.is_empty());
        }
        return;
    }
    // Reserve all rows, paint only those intersecting the scroll viewport.
    let clip = ui.clip_rect();
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), 46. * filtered.len() as f32),
        Sense::hover(),
    );
    let start = ((clip.top() - rect.top()) / 46.).floor().max(0.) as usize;
    let end = ((clip.bottom() - rect.top()) / 46.).ceil().max(0.) as usize;
    for (i, item) in filtered.iter().enumerate().take(end).skip(start) {
        let path = text(item, "path");
        let dir = item["dir"] == true;
        let attached = app.view.attachments.iter().any(|p| p == path);
        let mut r = section(rect, i as f32 * 46., 44.);
        if !dir && let Some(stamp) = item["stamp"].as_str() {
            let trash = Rect::from_center_size(r.right_center() - vec2(21., 0.), Vec2::splat(42.));
            r.max.x = trash.left() - 1.;
            let hint = format!("Remove {path}");
            if button(ui, trash, &hint, C::TRANSPARENT, C::TRANSPARENT, 14)
                .on_hover_text(&hint)
                .clicked()
            {
                if editable(app.state) {
                    app.view.workspace.pending = Some((path.into(), stamp.into()));
                } else {
                    app.view.notice =
                        "Finish active work and use a writable mode to remove files.".into();
                }
            }
            icon(ui, trash, "\u{e872}", 18., c.muted);
        }
        let hint = if dir {
            format!("Browse {path}")
        } else if attached {
            format!("Detach {path}")
        } else {
            format!("Attach {path}")
        };
        let response = button(
            ui,
            r,
            &hint,
            if attached {
                mix(c.surface, c.accent, 0.12)
            } else {
                C::TRANSPARENT
            },
            C::TRANSPARENT,
            12,
        );
        let left = Rect::from_center_size(r.left_center() + vec2(21., 0.), Vec2::splat(24.));
        if dir {
            ui.painter()
                .rect_filled(left.expand(4.), 10, mix(c.surface, c.accent, 0.13));
        }
        icon(
            ui,
            left,
            if dir { "\u{e2c8}" } else { "\u{e873}" },
            19.,
            if dir { c.text } else { c.muted },
        );
        line(
            ui,
            Rect::from_min_max(r.min + vec2(41., 0.), r.max - vec2(36., 0.)),
            name(path),
            font(14.),
            c.text,
        );
        icon(
            ui,
            left.translate(vec2(r.width() - 42., 0.)),
            if dir {
                "\u{e5cc}"
            } else if attached {
                "\u{e5ca}"
            } else {
                "\u{e226}"
            },
            18.,
            if attached { c.accent } else { c.muted },
        );
        if response.on_hover_text(hint).clicked() {
            if dir {
                list(app, path);
            } else {
                attach(app, path);
            }
        }
    }
}

fn empty(app: &mut Native, ui: &mut Ui, c: Colors, folder: &str, filtered: bool) {
    let (title, hint, action) = if filtered {
        ("No matches", "Try a different file name.", "Clear filter")
    } else if folder.is_empty() {
        (
            "No visible files",
            "Open a project to browse and attach files.",
            "Change folder",
        )
    } else {
        (
            "No visible files",
            "Choose another folder in this project.",
            "Go up a level",
        )
    };
    let space = (ui.clip_rect().bottom() - ui.cursor().top() - 200.).max(0.);
    ui.add_space((space * 0.38).min(132.));
    ui.vertical_centered(|ui| {
        let mark = row(ui, 82.);
        let pos = mark.center();
        let paint = ui.painter();
        if filtered {
            let r = Rect::from_center_size(pos, Vec2::splat(58.));
            paint.circle_filled(pos, 29., mix(c.surface, c.accent, 0.15));
            icon(ui, r, "\u{e8b6}", 29., c.text);
        } else {
            // A small open folder, drawn locally with theme colors.
            let tint = mix(c.surface, c.accent, 0.54);
            let back = Rect::from_center_size(pos, vec2(62., 44.));
            paint.rect_filled(back, 7, tint);
            paint.rect_filled(
                Rect::from_min_size(back.min - vec2(0., 5.), vec2(25., 14.)),
                5,
                tint,
            );
            let page = Rect::from_center_size(pos - vec2(0., 6.), vec2(48., 40.));
            paint.rect_filled(page, 6, c.surface);
            paint.rect_filled(
                Rect::from_min_size(page.min + vec2(7., 6.), vec2(22., 3.)),
                2,
                c.muted,
            );
            paint.rect_filled(
                Rect::from_center_size(pos + vec2(0., 7.), vec2(68., 34.)),
                7,
                c.accent,
            );
        }
        ui.label(RichText::new(title).font(bold(18.)).color(c.text));
        ui.add_space(6.);
        ui.label(RichText::new(hint).font(font(13.)).color(c.muted));
        ui.add_space(14.);
        let (target, _) =
            ui.allocate_exact_size(vec2(ui.available_width().min(155.), 44.), Sense::hover());
        if button(ui, target, action, c.surface, c.border, 14).clicked() {
            if filtered {
                app.view.workspace.query.clear();
            } else if folder.is_empty() {
                let ws = &mut app.view.workspace;
                ws.draft.clone_from(&ws.root);
                ws.editing = true;
                ws.focus_project = true;
            } else {
                list(app, parent(folder));
            }
        }
        center_text(ui, target, action, medium(14.), c.text);
    });
}

fn footer(app: &mut Native, ui: &mut Ui, c: Colors) {
    let r = row(ui, 48.);
    ui.painter().rect_filled(r, 16, c.glass);
    let narrow = r.width() < 304.;
    let split = r.width() / 3.;
    for (index, (label, cmd)) in [
        (if narrow { "Chat" } else { "Conversation" }, ""),
        (if narrow { "Agents" } else { "Subagents" }, "/subagents"),
        ("Tasks", "/tasks"),
    ]
    .into_iter()
    .enumerate()
    {
        let tab = Rect::from_min_size(
            r.min + vec2(index as f32 * split + 3., 3.),
            vec2(split - 6., 42.),
        );
        let color = if cmd.is_empty() {
            c.surface
        } else {
            C::TRANSPARENT
        };
        if button(ui, tab, label, color, C::TRANSPARENT, 14).clicked() {
            if cmd.is_empty() {
                app.view.page = Page::Chat;
            } else {
                command(app, cmd);
            }
        }
        center_text(
            ui,
            tab,
            label,
            medium(if narrow { 12. } else { 13. }),
            if cmd.is_empty() { c.text } else { c.muted },
        );
    }
    ui.add_space(5.);
    let card = row(ui, 62.);
    ui.painter().rect_filled(card, 17, c.surface);
    let mut context = card;
    context.max.x = card.center().x - 3.;
    let usage = context.translate(vec2(context.width() + 6., 0.));
    if button(ui, context, "Context", C::TRANSPARENT, C::TRANSPARENT, 14).clicked() {
        command(app, "/context");
    }
    if button(ui, usage, "Usage", C::TRANSPARENT, C::TRANSPARENT, 14).clicked() {
        app.view.page = Page::Usage;
    }
    ui.painter().vline(
        card.center().x,
        card.shrink(13.).y_range(),
        Stroke::new(1., c.border),
    );
    let pct = app.state["context"].as_u64().map(|n| n.min(100));
    let tokens = app.state["tokens"]
        .as_u64()
        .map_or_else(|| "—".into(), |n| n.to_string());
    let ctx = context.shrink2(vec2(12., 0.));
    line(
        ui,
        section(ctx, 8., 23.),
        &pct.map_or_else(|| "Context —".into(), |n| format!("Context ~{n}%")),
        font(13.),
        c.text,
    );
    let track = section(ctx, 40., 5.);
    ui.painter()
        .rect_filled(track, 3, mix(c.surface, c.text, 0.12));
    if let Some(n) = pct.filter(|&n| n > 0) {
        let fill = Rect::from_min_size(
            track.min,
            vec2(track.width() * n as f32 / 100., track.height()),
        );
        ui.painter().rect_filled(fill, 3, c.accent);
    }
    let mut meter = usage.shrink2(vec2(12., 0.));
    meter.max.x -= 13.;
    line(ui, section(meter, 8., 23.), "Tokens", font(13.), c.muted);
    line(ui, section(meter, 31., 22.), &tokens, medium(15.), c.text);
    icon(
        ui,
        Rect::from_center_size(usage.right_center() - vec2(15., 0.), Vec2::splat(22.)),
        "\u{e5cc}",
        17.,
        c.muted,
    );
}

pub(super) fn workspace(app: &mut Native, ui: &mut Ui, c: Colors, overlay: bool) {
    let area = ui.max_rect();
    ui.painter().rect_filled(
        area,
        0,
        if overlay {
            c.base
        } else {
            mix(c.base, c.text, 0.025)
        },
    );
    let bounds = area.shrink2(vec2(12., 10.));
    if bounds.width() < 155. || bounds.height() < 56. {
        let close = Rect::from_center_size(area.center(), Vec2::splat(40.));
        if icon_button(
            ui,
            close,
            "Close workspace",
            "\u{e5cd}",
            c.text,
            c.glass,
            c.border,
        )
        .clicked()
        {
            if overlay {
                app.view.page = Page::Chat;
            } else {
                app.view.sidebar_hidden = true;
            }
        }
        return;
    }
    let mut body = child(ui, bounds, "project");
    body.spacing_mut().item_spacing.y = 0.;
    header(app, &mut body, c, overlay);
    body.add_space(8.);
    let pinned = bounds.height() >= 430.;
    let height = (body.available_height() - if pinned { 126. } else { 0. }).max(1.);
    ScrollArea::vertical()
        .id_salt(("project-entries", text(app.state, "folder")))
        .auto_shrink([false, false])
        .max_height(height)
        .show(&mut body, |ui| {
            project(app, ui, c);
            entries(app, ui, c);
            if !pinned {
                ui.add_space(10.);
                footer(app, ui, c);
            }
        });
    if pinned {
        body.add_space(10.);
        footer(app, &mut body, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trash_requires_confirmation_and_undo_is_bound_to_the_host_token() {
        let ctx = egui::Context::default();
        install(&ctx);
        let mut state = json!({"workspace":"/project","session":"one",
            "files":[{"path":"example.md","stamp":"v1","dir":false}]});
        let mut view = View::default();
        view.attachments.push("example.md".into());
        let mut click = |state: &Value, target: &str| {
            let mut op = None;
            let mut position = egui::Pos2::ZERO;
            for pressed in [None, Some(true), Some(false)] {
                let events = pressed.map_or_else(Vec::new, |pressed| {
                    vec![
                        egui::Event::PointerMoved(position),
                        egui::Event::PointerButton {
                            pos: position,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ]
                });
                let frame = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(360., 720.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let mut app = Native {
                            state,
                            view: &mut view,
                            action: None,
                            busy: false,
                        };
                        let c = app.view.colors(ui, app.state);
                        c.apply(ui);
                        workspace(&mut app, ui, c, true);
                        if let Some(action) = app.action {
                            assert!(op.replace(action).is_none());
                        }
                    },
                );
                if pressed.is_none() {
                    position = frame
                        .shapes
                        .iter()
                        .find_map(|v| match &v.shape {
                            egui::Shape::Text(t) if t.galley.text() == target => {
                                Some(t.visual_bounding_rect().center())
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("missing {target}"));
                }
            }
            op
        };
        assert!(click(&state, "\u{e872}").is_none());
        assert!(click(&state, "Cancel").is_none());
        assert!(click(&state, "\u{e872}").is_none());
        assert_eq!(
            click(&state, "Move to trash"),
            Some(
                json!({"op":"trash_file","workspace":"/project","session":"one","confirmed":true,"path":"example.md","stamp":"v1"})
            )
        );
        state["files"] = json!([]);
        state["removedFile"] = json!({"path":"example.md","token":"issued"});
        assert_eq!(
            click(&state, "Undo"),
            Some(
                json!({"op":"undo_trash","workspace":"/project","session":"one","token":"issued"})
            )
        );
        assert!(view.attachments.is_empty());
    }

    #[test]
    fn sidebar_routes_survive_small_windows_without_dispatch() {
        let ctx = egui::Context::default();
        install(&ctx);
        let state = json!({
            "workspace":"/projects/example",
            "files":[],
            "tokens":413,
            "context":8,
            "status":"hidden runtime status"
        });
        let mut view = View::default();
        for size in [
            vec2(360., 640.),
            vec2(390., 844.),
            vec2(768., 390.),
            vec2(255., 202.),
        ] {
            for (page, label) in [
                (Page::Workspace, "Workspace"),
                (Page::Memory, "New note"),
                (Page::Usage, "Usage"),
            ] {
                view.page = page;
                let frame = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                        ..Default::default()
                    },
                    |ui| {
                        let mut app = Native {
                            state: &state,
                            view: &mut view,
                            action: None,
                            busy: false,
                        };
                        let c = app.view.colors(ui, app.state);
                        c.apply(ui);
                        if page == Page::Workspace {
                            workspace(&mut app, ui, c, true);
                        } else {
                            menus::page(&mut app, ui, c, page);
                        }
                        assert!(app.action.is_none());
                    },
                );
                let labels = frame
                    .shapes
                    .iter()
                    .filter_map(|item| match &item.shape {
                        egui::Shape::Text(t) => Some(t.galley.text()),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert!(labels.contains(&label), "{size:?} missing {label}");
                assert!(!labels.contains(&"hidden runtime status"));
            }
        }
    }
}
