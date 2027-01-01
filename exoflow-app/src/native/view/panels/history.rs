//! History controls only change saved conversations through the attached TUI.
//! Stable session IDs keep confirmations bound to their original selection
//! while timestamps, labels and ordering change in a fresh snapshot.
use super::*;
use std::collections::BTreeSet;

#[derive(Default)]
pub(in crate::native::view) struct Drawer {
    query: String,
    filter: usize,
    pub(super) searching: bool,
    archived: bool,
    selection: BTreeSet<String>,
    mode: Mode,
    title: String,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Mode {
    #[default]
    Browse,
    Menu,
    Rename,
    Select,
    Confirm,
}

impl Drawer {
    fn key(&self) -> &'static str {
        if self.archived {
            "archivedSessions"
        } else {
            "sessions"
        }
    }

    pub(super) fn reset(&mut self) {
        self.mode = Mode::Browse;
        self.selection.clear();
        self.title.clear();
    }

    pub(super) fn toggle_search(&mut self) {
        self.reset();
        self.searching = !self.searching;
        self.query.clear();
        self.filter = 0;
    }

    fn toggle_item(&mut self, id: &str) -> bool {
        if !self.selection.remove(id) {
            if self.selection.len() >= 32 {
                return false;
            }
            self.selection.insert(id.into());
        }
        true
    }

    fn choose(&mut self, id: &str, title: &str) {
        let close = self.mode == Mode::Menu && self.selection.contains(id);
        self.reset();
        if !close {
            self.mode = Mode::Menu;
            self.selection.insert(id.into());
            self.title = title.into();
        }
    }

    pub(super) fn search(&mut self, ui: &mut Ui) {
        ui.add(
            TextEdit::singleline(&mut self.query)
                .hint_text("Search chats")
                .desired_width(ui.available_width())
                .char_limit(150),
        );
        ui.add_space(8.);
        if !self.archived {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                for (i, label) in ["All", "Running", "Pending"].iter().enumerate() {
                    if ui
                        .add(
                            egui::Button::new(*label)
                                .selected(self.filter == i)
                                .corner_radius(18),
                        )
                        .clicked()
                    {
                        self.filter = i;
                    }
                }
            });
        }
    }

    pub(super) fn footer_height(&mut self, state: &Value) -> f32 {
        if self.selection.iter().any(|id| {
            !rows(state, self.key())
                .iter()
                .any(|item| text(item, "id") == id)
        }) {
            // A vanished target invalidates the entire confirmation.
            self.reset();
        }
        match self.mode {
            Mode::Browse => 48.,
            Mode::Menu => 126.,
            Mode::Rename => 98.,
            Mode::Select | Mode::Confirm => 82.,
        }
    }
}

fn send(app: &mut Native, action: &str) {
    let d = &app.view.drawer;
    let mut op = json!({"op":"history","action":action,"ids":d.selection});
    match action {
        "delete" if d.mode == Mode::Confirm => op["confirmed"] = json!(true),
        "delete" => return,
        "rename" => op["text"] = json!(d.title.trim()),
        _ => {}
    }
    if app.dispatch(op) {
        app.view.drawer.reset();
    }
}

fn pill(ui: &Ui, r: Rect, label: &str, fill: C, fg: C) -> bool {
    let hit = button(ui, r, label, fill, C::TRANSPARENT, 13);
    center_text(ui, r, label, medium(14.), fg);
    hit.clicked()
}

pub(super) fn actions(app: &mut Native, ui: &mut Ui, c: Colors, r: Rect) -> bool {
    let d = &mut app.view.drawer;
    if d.mode == Mode::Browse {
        return false;
    }
    let (verb, op) = if d.archived {
        ("Restore", "restore")
    } else {
        ("Archive", "archive")
    };
    let count = d.selection.len();
    let mut body = child(ui, r, "chat-actions");
    ScrollArea::vertical()
        .id_salt(("edit-list", d.mode as u8))
        .auto_shrink([false, false])
        .show(&mut body, |ui| {
            ui.spacing_mut().item_spacing.y = 4.;
            let mode = app.view.drawer.mode;
            let mut save = false;
            if mode == Mode::Rename {
                let title = &mut app.view.drawer.title;
                let edit = ui.add_sized(
                    [ui.available_width(), 42.],
                    TextEdit::singleline(title)
                        .hint_text("Chat title")
                        .char_limit(120),
                );
                save = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            } else {
                let (head, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
                let label = match mode {
                    Mode::Confirm if count == 1 => {
                        let d = &app.view.drawer;
                        let title = rows(app.state, d.key())
                            .iter()
                            .find(|item| d.selection.contains(text(item, "id")))
                            .map_or("saved chat", |item| text(item, "title"));
                        format!("Delete “{title}”?")
                    }
                    Mode::Confirm => format!("Delete {count} saved chats?"),
                    Mode::Select => format!("{count} selected"),
                    _ => app.view.drawer.title.clone(),
                };
                line(ui, left_pad(head, 4.), &label, medium(14.), c.text);
            }
            let split = |ui: &mut Ui| {
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::hover());
                let half = vec2((r.width() - 6.) / 2., r.height());
                (
                    Rect::from_min_size(r.min, half),
                    Rect::from_min_size(r.min + vec2(half.x + 6., 0.), half),
                )
            };
            let (left, right) = split(ui);
            if matches!(mode, Mode::Menu | Mode::Select) {
                if count > 0 {
                    if pill(ui, left, verb, c.glass, c.text) {
                        send(app, op);
                        return;
                    }
                    if pill(ui, right, "Delete", mix(c.glass, c.error, 0.09), c.error) {
                        app.view.drawer.mode = Mode::Confirm;
                        return;
                    }
                } else {
                    if pill(
                        ui,
                        Rect::from_min_max(left.min, right.max),
                        "Cancel",
                        c.glass,
                        c.text,
                    ) {
                        app.view.drawer.reset();
                    }
                    return;
                }
                if mode == Mode::Menu {
                    let (rename, cancel) = split(ui);
                    if pill(ui, rename, "Rename", c.glass, c.text) {
                        app.view.drawer.mode = Mode::Rename;
                    }
                    if pill(ui, cancel, "Cancel", c.surface, c.muted) {
                        app.view.drawer.reset();
                    }
                }
            } else {
                // A second tap in the original Delete position must never confirm.
                let (cancel, accept) = if mode == Mode::Confirm {
                    (right, left)
                } else {
                    (left, right)
                };
                if pill(ui, cancel, "Cancel", c.glass, c.text) {
                    app.view.drawer.reset();
                    return;
                }
                if mode == Mode::Confirm && pill(ui, accept, "Delete", c.error, c.base) {
                    send(app, "delete");
                } else if mode == Mode::Rename
                    && !app.view.drawer.title.trim().is_empty()
                    && (pill(ui, accept, "Save", c.accent, c.on_accent) || save)
                {
                    send(app, "rename");
                }
            }
        });
    true
}

fn tabs(ui: &mut Ui, d: &mut Drawer, c: Colors) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::hover());
    let w = (r.width() - 44.) * 0.5;
    for (i, label) in ["Chats", "Archived"].iter().enumerate() {
        let part = Rect::from_min_size(r.min + vec2(w * i as f32, 0.), vec2(w, 42.));
        let selected = d.archived == (i == 1);
        let fg = if selected { c.accent } else { c.muted };
        if button(ui, part, label, C::TRANSPARENT, C::TRANSPARENT, 10).clicked() && !selected {
            d.reset();
            d.archived = i == 1;
            d.filter = 0;
        }
        center_text(ui, part, label, medium(14.), fg);
        if selected {
            ui.painter().hline(
                part.shrink(10.).x_range(),
                part.bottom() - 2.,
                Stroke::new(2., fg),
            );
        }
    }
    let select = Rect::from_center_size(r.right_center() - vec2(21., 0.), Vec2::splat(42.));
    let selecting = d.mode == Mode::Select;
    if icon_button(
        ui,
        select,
        if selecting {
            "Cancel selection"
        } else {
            "Select chats"
        },
        if selecting { "\u{e5cd}" } else { "\u{e834}" },
        c.muted,
        C::TRANSPARENT,
        C::TRANSPARENT,
    )
    .clicked()
    {
        d.reset();
        if !selecting {
            d.mode = Mode::Select;
        }
    }
}

fn activity_date(item: &Value) -> Option<chrono::NaiveDate> {
    text(item, "updated")
        .parse::<i64>()
        .ok()
        .and_then(chrono::DateTime::from_timestamp_secs)
        .or_else(|| {
            text(item, "id")
                .split('-')
                .next()?
                .parse::<i64>()
                .ok()
                .and_then(chrono::DateTime::from_timestamp_micros)
        })
        .map(|d| d.with_timezone(&chrono::Local).date_naive())
}

pub(super) fn list(app: &mut Native, ui: &mut Ui, c: Colors) {
    tabs(ui, &mut app.view.drawer, c);
    let active = text(app.state, "session");
    let pending = prompts::open(app.state) || app.state["queued"].as_u64().unwrap_or(0) > 0;
    let query = app.view.drawer.query.trim().to_lowercase();
    let today = chrono::Local::now().date_naive();
    let mut group = None;
    for item in rows(app.state, app.view.drawer.key()) {
        let id = text(item, "id");
        let title = text(item, "title");
        let current = id == active;
        let running = current && app.state["running"] == true;
        let d = &app.view.drawer;
        if (!query.is_empty() && !title.to_lowercase().contains(&query))
            || d.filter == 1 && !running
            || d.filter == 2 && !(current && pending)
        {
            continue;
        }
        let section = match activity_date(item).map(|date| (today - date).num_days()) {
            Some(0) => "Today",
            Some(1) => "Yesterday",
            Some(2..=6) => "Last 7 days",
            _ => "Earlier",
        };
        if group != Some(section) {
            group = Some(section);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
            line(ui, left_pad(r, 9.), section, medium(12.), c.muted);
        }
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
        let d = &app.view.drawer;
        let selected = d.selection.contains(id);
        let selecting = d.mode == Mode::Select;
        let focused = selected || current && !selecting;
        if focused {
            ui.painter()
                .rect_filled(r, 13, mix(c.surface, c.accent, 0.15));
        }
        let mut main = r;
        main.max.x -= 44.;
        let hit = button(ui, main, id, C::TRANSPARENT, C::TRANSPARENT, 12);
        let mut name = main.shrink2(vec2(10., 0.));
        if running || current && pending {
            let status = if running { "Running" } else { "Pending" };
            name.max.x -= 58.;
            line(
                ui,
                left_pad(main, main.width() - 61.),
                status,
                medium(12.),
                c.accent,
            );
        }
        line(
            ui,
            name,
            title,
            font(15.),
            if focused { c.accent } else { c.text },
        );
        let more = Rect::from_center_size(r.right_center() - vec2(22., 0.), Vec2::splat(42.));
        let toggle = button(
            ui,
            more,
            &format!("Chat options {id}"),
            C::TRANSPARENT,
            C::TRANSPARENT,
            16,
        );
        if selecting {
            icon(
                ui,
                more,
                if selected { "\u{e834}" } else { "\u{e835}" },
                20.,
                if selected { c.accent } else { c.muted },
            );
        } else {
            for offset in [-6., 0., 6.] {
                ui.painter()
                    .circle_filled(more.center() + vec2(offset, 0.), 1.75, c.muted);
            }
        }
        if selecting && (toggle.clicked() || hit.clicked()) {
            if !app.view.drawer.toggle_item(id) {
                app.view.notice = "Select up to 32 chats at a time.".into();
            }
        } else if toggle.clicked() || d.archived && hit.clicked() {
            app.view.drawer.choose(id, title);
        } else if hit.clicked() && (current || app.dispatch(json!({"op":"session","id":id}))) {
            app.view.drawer.reset();
            app.view.page = Page::Chat;
        }
    }
    if group.is_none() {
        ui.add_space(18.);
        let d = &app.view.drawer;
        let msg = if d.searching {
            "No matching chats"
        } else if d.archived {
            "No archived chats"
        } else {
            "No saved chats yet"
        };
        ui.vertical_centered(|ui| ui.label(RichText::new(msg).font(font(14.)).color(c.muted)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_delete_requires_confirmation_and_a_stable_selection() {
        let mut view = View::default();
        let mut state =
            json!({"sessions":[{"id":"a","title":"First"},{"id":"b","title":"Second"}]});
        let mut app = Native {
            view: &mut view,
            state: &state,
            busy: false,
            action: None,
        };
        app.view.drawer.choose("a", "First");
        send(&mut app, "delete");
        assert!(app.action.is_none());
        app.view.drawer.mode = Mode::Confirm;
        send(&mut app, "delete");
        assert_eq!(
            app.action.take(),
            Some(json!({"op":"history","action":"delete","ids":["a"],"confirmed":true}))
        );
        assert!(app.view.drawer.selection.is_empty());

        view.drawer.mode = Mode::Select;
        assert!(view.drawer.toggle_item("b"));
        assert!(view.drawer.toggle_item("a"));
        view.drawer.mode = Mode::Confirm;
        state["sessions"] = json!([{"id":"a"}]);
        view.drawer.footer_height(&state);
        assert!(view.drawer.selection.is_empty() && view.drawer.mode == Mode::Browse);
    }

    #[test]
    fn drawer_more_opens_action_controls_instead_of_switching_sessions() {
        let ctx = egui::Context::default();
        install(&ctx);
        let mut view = View {
            portrait: true,
            ..Default::default()
        };
        let state = json!({"sessions":[{"id":"sample","title":"Saved chat"}]});
        let mut app = Native {
            view: &mut view,
            state: &state,
            busy: false,
            action: None,
        };
        let mut click = |label: &str, x: Option<f32>| {
            let mut pos = egui::Pos2::ZERO;
            for pressed in [None, Some(true), Some(false)] {
                let mut events = vec![egui::Event::PointerMoved(pos)];
                if let Some(pressed) = pressed {
                    events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let frame = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(390., 844.))),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        let c = app.view.colors(ui, &state);
                        c.apply(ui);
                        drawer(&mut app, ui, c);
                    },
                );
                if pressed.is_none() {
                    pos = frame
                        .shapes
                        .iter()
                        .find_map(|shape| match &shape.shape {
                            egui::Shape::Text(t) if t.galley.text() == label => {
                                Some(t.visual_bounding_rect().center())
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("Missing {label}"));
                    if let Some(x) = x {
                        pos.x = x;
                    }
                }
            }
            app.action.take()
        };
        assert!(click("Saved chat", Some(350.)).is_none());
        assert_eq!(
            click("Archive", None),
            Some(json!({"op":"history","ids":["sample"],"action":"archive"}))
        );
    }

    #[test]
    fn activity_uses_modification_time_even_for_imported_chats() {
        let stamp = chrono::Local::now();
        let item = json!({"id":"1234-12","updated":format!("{:020}",stamp.timestamp())});
        assert_eq!(activity_date(&item), Some(stamp.date_naive()));
    }
}
