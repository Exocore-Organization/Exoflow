//! Presentation state stays local. Borrow the immutable session snapshot for
//! one frame and deliver at most one user action after all widgets are drawn.
use crate::Client;
use eframe::egui::{
    self, Align, Align2, Color32 as C, FontFamily, FontId, Frame, Layout, Rect, Response, RichText,
    ScrollArea, Sense, Stroke, TextEdit, Ui, UiBuilder, Vec2, pos2, vec2,
};
use serde_json::{Value, json};
mod alerts;
mod appearance;
mod devices;
mod festive;
mod fox;
mod memory;
mod notebook;
mod workspace;
use fox::Pet;
#[cfg(not(target_os = "android"))]
pub(crate) use fox::launcher_icon;
mod cards;
mod chat;
mod chess;
mod components;
mod games;
mod menus;
mod panels;
mod prompts;
mod runtime;
mod settings;
mod syntax;
mod updates;
use components::*;
use syntax::formatted;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Page {
    #[default]
    Chat,
    MiniGames,
    Game(games::Game),
    Drawer,
    Workspace,
    Settings,
    Options,
    Devices,
    Memory,
    Notebook,
    Syntax,
    Quick,
    Usage,
    Appearance,
    Pets,
    Updates,
    Models,
    Exocore,
    ExoLlmAI,
    Runtime,
}

#[derive(Default)]
pub struct View {
    page: Page,
    portrait: bool,
    drawer_hidden: bool,
    sidebar_hidden: bool,
    drawer: panels::Drawer,
    chess: chess::Chess,
    games_back: Page,
    workspace: workspace::Workspace,
    settings_query: String,
    from_settings: bool,
    dialog: prompts::Dialog,
    model_query: String,
    provider_url: String,
    username: String,
    text: String,
    suggestion_selected: usize,
    prefs: appearance::Preferences,
    updates: updates::Updates,
    syntax_draft: Option<u64>,
    memory: memory::Notes,
    notebook: notebook::Notebook,
    devices: devices::Devices,
    started: Option<std::time::Instant>,
    pet: Pet,
    heights: chat::Heights,
    attachments: Vec<String>,
    input_height: f32,
    input_focus: bool,
    input_session: String,
    editing: Option<u64>,
    shortcuts_open: bool,
    notice: String,
    alerts: alerts::Alerts,
}

pub fn install(ctx: &egui::Context) {
    components::install_fonts(ctx);
}

fn text<'a>(state: &'a Value, key: &str) -> &'a str {
    state[key].as_str().unwrap_or_default()
}

fn rows<'a>(state: &'a Value, key: &str) -> &'a [Value] {
    state[key].as_array().map_or(&[], Vec::as_slice)
}

struct Native<'a> {
    state: &'a Value,
    view: &'a mut View,
    action: Option<Value>,
    busy: bool,
}

impl Native<'_> {
    fn dispatch(&mut self, op: Value) -> bool {
        if self.busy || self.action.is_some() {
            self.view.notice = "Waiting for the terminal to respond. Try again shortly.".into();
            return false;
        }
        self.action = Some(op);
        self.view.notice.clear();
        true
    }
}

fn command(app: &mut Native<'_>, input: &str) {
    let op = match input {
        "/usage" => {
            app.view.page = Page::Usage;
            return;
        }
        "/settings" => {
            app.view.page = Page::Settings;
            return;
        }
        "/theme" => {
            app.view.page = Page::Appearance;
            return;
        }
        "/syntax" => {
            app.view.syntax_draft = None;
            app.view.page = Page::Syntax;
            return;
        }
        "/memory" => {
            app.view.memory.refresh();
            app.view.page = Page::Memory;
            return;
        }
        "/devices" => {
            app.view.page = Page::Devices;
            return;
        }
        "/new" => json!({"op":"new"}),
        "/models" if !rows(app.state, "models").is_empty() => {
            app.view.model_query.clear();
            app.view.page = Page::Models;
            return;
        }
        _ => json!({"op":"prompt","text":input}),
    };
    if app.dispatch(op) {
        app.view.page = Page::Chat;
    }
}

impl View {
    pub fn draw(&mut self, ui: &mut Ui, client: &mut Client) {
        self.prefs.load(&client.root);
        self.pet.load(&client.root);
        self.updates.tick(ui, &client.root);
        self.draw_content(ui, client);
        self.pet.launch(ui, self.colors(ui, &client.state));
        if self.page != Page::Updates && !prompts::open(&client.state) {
            self.updates.alert(ui, self.colors(ui, &client.state));
        }
    }
    fn draw_content(&mut self, ui: &mut Ui, client: &mut Client) {
        if self.page == Page::Chat {
            self.from_settings = false;
        }

        if let Some(draft) = client.draft.take() {
            if !self.text.is_empty() {
                self.text.push_str("\n\n");
            }
            self.text.push_str(&draft);
            self.notice = "Check the terminal conversation before resending.".into();
            self.input_focus = true;
        }
        let ctrl_comma = ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Comma));
        if ctrl_comma {
            self.from_settings = false;
            self.page = if self.page == Page::Runtime {
                Page::Chat
            } else {
                Page::Runtime
            };
        }
        if !client.connected {
            self.devices.disconnect();
        } else {
            if self.page != Page::Devices {
                self.devices.cancel_form();
            }
            self.devices.tick(ui.ctx());
        }
        if matches!(self.page, Page::MiniGames | Page::Game(_))
            && (!client.connected || !prompts::open(&client.state))
        {
            let mut frame = Native {
                view: self,
                state: &client.state,
                action: None,
                busy: client.busy,
            };
            games::show(&mut frame, ui, &client.root, client.connected);
            if let Some(op) = frame.action
                && client.connected
            {
                client.send(op);
            }
            return;
        }
        if !client.connected || self.page == Page::Runtime {
            if !client.connected {
                self.dialog = Default::default();
            }
            runtime::show(self, ui, client);
            return;
        }
        if text(&client.state, "username").is_empty() {
            runtime::onboard(self, ui, client);
            return;
        }
        let mut frame = Native {
            state: &client.state,
            view: self,
            action: None,
            busy: client.busy,
        };
        draw(&mut frame, ui);
        if let Some(op) = frame.action {
            client.send(op)
        }
    }
}

fn draw(app: &mut Native, ui: &mut Ui) {
    let colors = app.view.colors(ui, app.state);
    colors.apply(ui);
    let switching = app.view.input_session != text(app.state, "session");
    app.view.alerts.observe(app.state, switching);
    if switching {
        app.view.input_session = text(app.state, "session").to_owned();
        if app.view.editing.take().is_some() {
            app.view.text.clear();
        }
        app.view.shortcuts_open = false;
        app.view.attachments.clear();
        app.view.heights = Default::default();
        app.view.dialog = Default::default();
        app.view.suggestion_selected = 0;
        app.view.workspace = Default::default();
    }

    let screen = ui.available_rect_before_wrap();
    if screen.width() < 80. || screen.height() < 56. {
        return;
    }
    let portrait = screen.width() < 980.;
    app.view.portrait = portrait;
    let wide = screen.width() >= 1220.;
    let has_dialog = prompts::open(app.state);
    if !has_dialog && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        if (app.view.page == Page::Notebook && app.view.notebook.cancel_action())
            || app.view.workspace.cancel_remove()
        {
            return;
        }
        if app.view.page != Page::Chat {
            app.view.page = Page::Chat
        } else if !app.view.alerts.dismiss() && app.state["running"] == true {
            app.dispatch(json!({"op":"cancel"}));
        } else {
            app.view.notice.clear();
        }
    }
    if app.state["running"] == true {
        app.view.started.get_or_insert_with(std::time::Instant::now);
    } else {
        app.view.started = None;
    }
    let mut background = child(ui, screen, "background");
    if app.view.page != Page::Chat || has_dialog {
        background.disable();
    }
    let mut center = screen;
    if !portrait && !app.view.drawer_hidden {
        let r = Rect::from_min_size(
            screen.min,
            vec2((screen.width() * 0.22).clamp(280., 320.), screen.height()),
        );
        panels::drawer(app, &mut child(&mut background, r, "drawer"), colors);
        center.min.x = r.right();
    }
    if wide && !app.view.sidebar_hidden {
        let width = (screen.width() * 0.20).clamp(255., 326.);
        let r = Rect::from_min_max(pos2(screen.right() - width, screen.top()), screen.max);
        workspace::workspace(
            app,
            &mut child(&mut background, r, "workspace"),
            colors,
            false,
        );
        center.max.x = r.left();
    }
    background.painter().rect_filled(center, 0, colors.base);
    let column = center;
    let active = app.state["running"] == true;
    let empty = !alerts::narrative(app.state) && text(app.state, "stream").is_empty() && !active;
    if colors.modern && empty {
        festive::sky(&background, center, colors);
    }
    let mut main = child(&mut background, column, "main");
    let mut body = column;
    let header = if column.height() < 310. { 44. } else { 60. };
    top_bar(app, &main, colors, section(column, 0., header));
    body.min.y += header;
    let composer_height = (app.view.input_height.max(48.)
        + 24.
        + if app.view.editing.is_some() { 36. } else { 0. }
        + if app.view.attachments.is_empty() {
            0.
        } else {
            41.
        })
    .min(column.height() * 0.48);
    let approval = app.state["permission"].is_object();
    let composer_height = if approval {
        prompts::approval_height(app, column)
    } else {
        composer_height
    };
    let bottom = section(column, column.height() - composer_height, composer_height);
    body.max.y = bottom.top();
    if body.height() > 12. {
        if empty {
            welcome(app, &mut child(&mut main, body, "welcome"), colors)
        } else {
            chat::transcript(app, &mut child(&mut main, body, "transcript"), colors)
        }
    }
    if approval {
        prompts::approval(app, ui, colors, bottom);
    } else {
        chat::compose(app, &mut main, colors, bottom);
    }
    if !has_dialog
        && !matches!(
            app.view.page,
            Page::Chat | Page::Runtime | Page::MiniGames | Page::Game(_)
        )
    {
        panels::overlay(app, ui, colors, screen);
    }
    if !has_dialog && app.view.page == Page::Chat {
        app.view
            .alerts
            .paint(ui, colors, body, &mut app.view.notice);
    }
    if app.view.page == Page::Notebook
        && let Some(draft) = app.view.notebook.review.take()
    {
        if app.view.text.is_empty() && app.view.attachments.is_empty() && draft.len() <= 65536 {
            app.view.text = draft;
            app.view.input_focus = true;
            app.view.page = Page::Chat;
        } else {
            app.view.notebook.error = "Finish the current draft before adding your response.";
        }
    }
    if has_dialog && !approval {
        prompts::draw(app, ui, colors, screen)
    }
}

// Keep custom provider labels and wire IDs intact. The free catalogue
// sometimes returns a slug as the label.
fn display_name(label: &str) -> String {
    if !label.ends_with("-free") || label.contains([' ', '/', ':']) {
        return label.to_owned();
    }
    label
        .split('-')
        .map(|part| match part {
            other => {
                let mut word = other.to_owned();
                if let Some(first) = word.get_mut(..1) {
                    first.make_ascii_uppercase();
                }
                word
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
}

fn model_label(state: &Value) -> &str {
    [text(state, "modelLabel"), text(state, "model")]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or("Choose model")
}

fn top_bar(app: &mut Native, ui: &Ui, c: Colors, area: Rect) {
    let size = (area.height() - 6.).min(44.);
    let at = |x| Rect::from_center_size(pos2(x, area.center().y), Vec2::splat(size));
    let menu = at(area.left() + 8. + size / 2.);
    if button(ui, menu, "Chats", c.glass, c.border, 24)
        .on_hover_text("Chats")
        .clicked()
    {
        if app.view.portrait {
            app.view.page = Page::Drawer
        } else {
            app.view.drawer_hidden = !app.view.drawer_hidden;
        }
    }
    for i in 0..3 {
        let p = menu.center() + vec2(-7., (i - 1) as f32 * 4.);
        ui.painter().line_segment(
            [p, p + vec2(15. - i as f32 * 4., 0.)],
            Stroke::new(1.5, c.text),
        );
    }
    let files = at(area.right() - 8. - size / 2.);
    let usage = if area.width() >= 270. {
        if icon_button(
            ui,
            files,
            "Workspace",
            "\u{e2c8}",
            c.text,
            c.glass,
            c.border,
        )
        .clicked()
        {
            app.view.page = Page::Workspace;
        }
        files.translate(vec2(-size - 8., 0.))
    } else {
        files
    };
    let used = app.state["context"].as_u64().unwrap_or_default().min(100);
    if button(ui, usage, "Usage", c.glass, c.border, 24)
        .on_hover_text(format!("Usage · {used}% context"))
        .clicked()
    {
        app.view.page = Page::Usage;
    }
    let origin = usage.center();
    ui.painter()
        .circle_stroke(origin, 9., Stroke::new(3., mix(c.glass, c.text, 0.15)));
    let angle = std::f32::consts::TAU;
    let point = |t: f32| origin + Vec2::angled((t - 0.25) * angle) * 9.;
    ui.painter().circle_filled(point(0.), 1.5, c.text);
    if used > 0 {
        let arc = (0..=used).map(|i| point(i as f32 / 100.)).collect();
        ui.painter()
            .add(egui::Shape::line(arc, Stroke::new(3., c.accent)));
    }
    let picker = Rect::from_min_max(
        menu.right_top() + vec2(8., 0.),
        usage.left_bottom() - vec2(8., 0.),
    );

    if picker.width() > 22. {
        let label = model_label(app.state);
        let plan = app.state["plan"] == true;
        if button(
            ui,
            picker,
            "Choose model",
            if c.modern { c.surface } else { c.base },
            if plan { c.accent } else { c.border },
            24,
        )
        .on_hover_text(label)
        .clicked()
        {
            app.view.page = Page::Quick;
        }
        let name = if plan {
            format!("Plan · {}", display_name(label))
        } else {
            display_name(label)
        };
        let mut inside = picker.shrink2(vec2(14., 0.));
        if inside.width() >= 155. {
            icon(
                ui,
                Rect::from_center_size(inside.right_center() - vec2(6., 0.), Vec2::splat(18.)),
                "\u{e5cf}",
                18.,
                c.muted,
            );
            inside.max.x -= 20.;
        }
        let title = text(app.state, "title");
        if !title.is_empty()
            && (alerts::narrative(app.state) || app.state["running"] == true)
            && picker.height() >= 40.
        {
            line(ui, section(inside, 3., 20.), title, bold(14.), c.text);
            line(ui, section(inside, 23., 16.), &name, font(12.), c.muted);
        } else {
            line(ui, inside, &name, font(15.), c.text);
        }
    }
}

fn welcome(app: &mut Native, ui: &mut Ui, c: Colors) {
    let bounds = ui.max_rect();
    let h = bounds.height();
    let small = h < 410.;
    let mascot = if small { 64. } else { 104. };
    let new_year = festive::year(c.modern, chrono::Local::now().date_naive());
    let offset = if small {
        6.
    } else {
        ((h - 395.) * 0.22).clamp(8., 124.)
    };
    ScrollArea::vertical()
        .id_salt("welcome")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let center = |ui: &mut Ui, width: f32, height: f32| {
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
                Rect::from_center_size(row.center(), vec2(width.min(row.width() - 8.), height))
            };
            let hero = |ui: &mut Ui, app: &mut Native| {
                ui.add_space(offset);
                if c.pet || new_year.is_some() {
                    let r = center(ui, mascot, mascot);
                    if new_year.is_some() {
                        festive::celebrate(ui, r, c);
                    }
                    app.view.pet.show(ui, r, c, false);
                    ui.add_space(if small { 6. } else { 23. });
                }
                let user = text(app.state, "username");
                let title = if user.trim().is_empty() {
                    "Welcome back!".to_owned()
                } else {
                    format!("Hi, {user}!")
                };
                let greeting = center(ui, 400., 26.);
                let mut job = egui::text::LayoutJob::simple_singleline(title, medium(17.), c.text);
                job.wrap = egui::text::TextWrapping::truncate_at_width(greeting.width());
                let galley = ui.painter().layout_job(job);
                ui.painter()
                    .galley(greeting.center() - galley.size() * 0.5, galley, c.text);
                let headline = new_year.map_or_else(
                    || "What shall we build?".to_owned(),
                    |year| format!("Happy New Year {year}!"),
                );
                let r = center(ui, 420., 30.);
                let size = (r.width() / 10.8).clamp(14., 25.);
                center_text(
                    ui,
                    r,
                    &headline,
                    bold(size),
                    if c.modern { c.accent } else { c.text },
                );
            };
            let suggestions = |ui: &mut Ui, app: &mut Native| {
                for (label, prompt) in [
                    (
                        "Explore this workspace",
                        "Read the project structure and explain how the main parts fit together.",
                    ),
                    (
                        "Help me plan a new project",
                        "Help me plan a new project. Ask what I want to build first.",
                    ),
                    (
                        "Review my changes",
                        "Review the current changes in this workspace for bugs and missing tests.",
                    ),
                ] {
                    let w = ui
                        .painter()
                        .layout_no_wrap(label.into(), font(14.), c.muted)
                        .size()
                        .x
                        + 32.;
                    let r = center(ui, w, 40.);
                    if button(
                        ui,
                        r,
                        label,
                        c.glass,
                        if c.modern { c.border } else { C::TRANSPARENT },
                        18,
                    )
                    .clicked()
                    {
                        if !app.view.text.is_empty() {
                            app.view.text.push('\n');
                        }
                        app.view.text.push_str(prompt);
                        app.view.input_focus = true;
                    }
                    center_text(ui, r, label, font(14.), c.muted);
                    ui.add_space(7.);
                }
                let r = center(ui, 280., 42.);
                let name = if app.state["plan"] == true {
                    "Plan mode"
                } else {
                    "Agent mode"
                };
                if button(ui, r, name, C::TRANSPARENT, C::TRANSPARENT, 20)
                    .on_hover_text("Model and mode")
                    .clicked()
                {
                    app.view.page = Page::Quick;
                }
                let enabled = app.state["thinking"] == true;
                let caption = if enabled {
                    format!("{name}  ·  Thinking on")
                } else {
                    name.to_owned()
                };
                center_text(ui, r, &caption, medium(14.), c.text);
                let p = r.center() - vec2(if enabled { 100. } else { 53. }, 0.);
                for (x, y) in [(0., 0.), (0., -4.), (0., 4.), (-4., 0.), (4., 0.)] {
                    ui.painter().rect_filled(
                        Rect::from_center_size(p + vec2(x, y), Vec2::splat(4.)),
                        0,
                        c.accent,
                    );
                }
            };
            if small && ui.available_width() >= 530. {
                ui.columns(2, |columns| {
                    columns[0].add_space(((h - 144.) * 0.5).max(0.));
                    hero(&mut columns[0], app);
                    columns[1].add_space(((h - 183.) * 0.5).max(0.));
                    suggestions(&mut columns[1], app);
                });
            } else {
                hero(ui, app);
                ui.add_space(if small { 10. } else { 32. });
                suggestions(ui, app);
            }
        });
}

#[cfg(test)]
mod tests;
