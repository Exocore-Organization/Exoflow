use super::*;

mod history;
pub(super) use history::Drawer;

pub(super) fn row(ui: &mut Ui, c: Colors, text: &str, glyph: &str, active: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 43.), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text));
    let fg = if active { c.accent } else { c.text };
    if active || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(
            rect,
            14,
            if active {
                mix(c.surface, c.accent, 0.15)
            } else {
                c.glass
            },
        );
    }
    icon(
        ui,
        Rect::from_center_size(pos2(rect.left() + 21., rect.center().y), Vec2::splat(22.)),
        glyph,
        20.,
        if active { fg } else { c.muted },
    );
    line(
        ui,
        left_pad(rect.shrink2(vec2(8., 0.)), 34.),
        text,
        medium(14.),
        fg,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn shortcut(app: &mut Native, label: &str) {
    match label {
        "Workspace" => app.view.page = Page::Workspace,
        "Remote devices" => command(app, "/devices"),
        "Memory" => command(app, "/memory"),
        games::TITLE => games::open(app.view),
        "Notebook" => {
            app.view.notebook.refresh();
            app.view.page = Page::Notebook;
        }
        "Plugins" | "Skills & plugins" => command(app, "/plugins"),
        _ => {}
    }
}

pub(super) fn drawer(app: &mut Native, ui: &mut Ui, c: Colors) {
    let screen = ui.max_rect();
    ui.painter().rect_filled(
        screen,
        0,
        if app.view.portrait {
            c.base
        } else {
            mix(c.base, c.text, 0.025)
        },
    );
    let bounds = screen.shrink2(vec2(14., 12.));
    let h = app
        .view
        .drawer
        .footer_height(app.state)
        .min((bounds.height() * 0.55).max(32.));
    let footer = section(bounds, bounds.height() - h, h);
    if !history::actions(app, ui, c, footer) {
        let side = (footer.width() / 3.).min(48.);
        let new = Rect::from_min_size(
            footer.min,
            vec2((footer.width() - side * 2. - 10.).min(138.), h),
        );
        if button(ui, new, "New chat", c.accent, C::TRANSPARENT, 16).clicked() {
            command(app, "/new");
        }
        if new.width() >= 108. {
            icon(
                ui,
                Rect::from_center_size(new.left_center() + vec2(22., 0.), Vec2::splat(22.)),
                "\u{e3c9}",
                18.,
                c.on_accent,
            );
            line(ui, left_pad(new, 39.), "New chat", medium(15.), c.on_accent);
        } else {
            icon(ui, new, "\u{e145}", 21., c.on_accent);
        }
        let settings = Rect::from_min_size(footer.right_top() - vec2(side, 0.), vec2(side, h));
        let search = settings.translate(-vec2(side, 0.));
        ui.painter()
            .rect_filled(Rect::from_min_max(search.min, settings.max), 16, c.glass);
        if icon_button(
            ui,
            search,
            "Search chats",
            "\u{e8b6}",
            if app.view.drawer.searching {
                c.accent
            } else {
                c.text
            },
            C::TRANSPARENT,
            C::TRANSPARENT,
        )
        .clicked()
        {
            app.view.drawer.toggle_search();
        }
        if icon_button(
            ui,
            settings,
            "Settings",
            "\u{e8b8}",
            c.text,
            C::TRANSPARENT,
            C::TRANSPARENT,
        )
        .clicked()
        {
            app.view.settings_query.clear();
            app.view.page = Page::Settings;
        }
    }
    let body = Rect::from_min_max(bounds.min, footer.right_top() - vec2(0., 10.));
    if !body.is_positive() {
        return;
    }
    let mut list = child(ui, body, "history");
    ScrollArea::vertical()
        .id_salt(("history-list", app.view.drawer.searching))
        .auto_shrink([false, false])
        .show(&mut list, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.), Sense::hover());
            line(ui, left_pad(head, 8.), "ExoFlow", bold(22.), c.text);
            if app.view.portrait
                && icon_button(
                    ui,
                    Rect::from_center_size(head.right_center() - vec2(22., 0.), Vec2::splat(44.)),
                    "Close chats",
                    "\u{e5cd}",
                    c.muted,
                    C::TRANSPARENT,
                    C::TRANSPARENT,
                )
                .clicked()
            {
                app.view.drawer.reset();
                app.view.page = Page::Chat;
            }
            if app.view.drawer.searching {
                app.view.drawer.search(ui);
                ui.add_space(10.);
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 58.), Sense::hover());
                let w = (r.width() - 10.) / 3.;
                for (i, (label, glyph)) in [
                    ("Notebook", "\u{e865}"),
                    ("Plugins", "\u{e9f4}"),
                    (games::TITLE, "\u{ea28}"),
                ]
                .into_iter()
                .enumerate()
                {
                    let tile =
                        Rect::from_min_size(r.min + vec2(i as f32 * (w + 5.), 0.), vec2(w, 58.));
                    let hint = if label == "Plugins" {
                        "Skills & plugins"
                    } else {
                        label
                    };
                    if button(ui, tile, hint, c.glass, C::TRANSPARENT, 14)
                        .on_hover_text(hint)
                        .clicked()
                    {
                        shortcut(app, label);
                    }
                    icon(ui, section(tile, 5., 25.), glyph, 20., c.accent);
                    center_text(
                        ui,
                        section(tile, 31., 20.),
                        if label == "Plugins" && w > 100. {
                            hint
                        } else {
                            label
                        },
                        medium(12.),
                        c.text,
                    );
                }
            } else {
                for (label, glyph) in [
                    ("Workspace", "\u{e2c8}"),
                    ("Skills & plugins", "\u{e9f4}"),
                    ("Remote devices", "\u{e30a}"),
                    ("Memory", "\u{e322}"),
                    ("Notebook", "\u{e865}"),
                    (games::TITLE, "\u{ea28}"),
                ] {
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 47.), Sense::hover());
                    if button(ui, r, label, C::TRANSPARENT, C::TRANSPARENT, 14).clicked() {
                        if label == "Workspace"
                            && !app.view.portrait
                            && ui.ctx().content_rect().width() >= 1220.
                        {
                            app.view.sidebar_hidden = !app.view.sidebar_hidden;
                        } else {
                            shortcut(app, label);
                        }
                    }
                    icon(
                        ui,
                        Rect::from_center_size(r.left_center() + vec2(20., 0.), Vec2::splat(28.)),
                        glyph,
                        20.,
                        c.muted,
                    );
                    line(ui, left_pad(r, 42.), label, medium(16.), c.text);
                }
            }
            ui.add_space(12.);
            history::list(app, ui, c);
        });
}

pub(super) fn overlay(app: &mut Native, ui: &mut Ui, c: Colors, screen: Rect) {
    let page = app.view.page;
    let mut r = screen;
    match page {
        Page::Drawer => r.max.x = r.left() + screen.width().min(430.),
        Page::Quick => {
            menus::quick(app, ui, c, screen);
            return;
        }
        Page::Usage
        | Page::Settings
        | Page::Appearance
        | Page::Pets
        | Page::Updates
        | Page::Syntax
        | Page::Devices
        | Page::Memory
        | Page::Notebook
            if screen.width() <= 580. => {}
        Page::Workspace => r.min.x = r.right() - r.width().min(410.),
        _ => {
            r = Rect::from_center_size(
                screen.center(),
                vec2(screen.width().min(580.), screen.height().min(800.)),
            );
            if page == Page::Options {
                let size = vec2(
                    (screen.width() - 16.).min(380.),
                    (screen.height() - 16.).min(248.),
                );
                r = Rect::from_center_size(
                    screen.center_bottom() - vec2(0., size.y / 2. + 8.),
                    size,
                );
            }
        }
    }
    if shade(ui, screen, r) {
        app.view.page = Page::Chat;
        return;
    }
    let panel = &mut child(ui, r, "overlay");
    if page == Page::Drawer {
        drawer(app, panel, c);
        return;
    }
    if page == Page::Workspace {
        workspace::workspace(app, panel, c, true);
        return;
    }
    if matches!(
        page,
        Page::Settings
            | Page::Usage
            | Page::Appearance
            | Page::Pets
            | Page::Updates
            | Page::Syntax
            | Page::Devices
            | Page::Memory
            | Page::Notebook
    ) {
        menus::page(app, panel, c, page);
        return;
    }
    panel.painter().rect_filled(r, 22, c.surface);
    let inner = &mut child(panel, r.shrink2(vec2(18., 14.)), "sheet");
    let title = match page {
        Page::Models => "Models",
        Page::Exocore => "Exocore",
        Page::ExoLlmAI => "ExoLlmAI",
        _ => "Options",
    };
    if heading(inner, c, title) {
        app.view.page = Page::Chat;
        return;
    }
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .id_salt(title)
        .show(inner, |ui| match page {
            Page::Models => providers(app, ui, c),
            Page::Exocore => models(app, ui, c, true),
            Page::ExoLlmAI => exollmai(app, ui, c),
            Page::Options => {
                if row(ui, c, "Attach text or code files", "\u{e226}", false) {
                    app.view.page = Page::Workspace;
                }
                if row(ui, c, "Tool permissions", "\u{e897}", false) {
                    command(app, "/access");
                }
                if row(ui, c, "Settings", "\u{e8b8}", false) {
                    app.view.page = Page::Settings;
                }
            }
            _ => {}
        });
}

pub(super) fn shade(ui: &Ui, screen: Rect, r: Rect) -> bool {
    ui.painter()
        .rect_filled(screen, 0, C::from_black_alpha(155));
    ui.interact(screen, ui.make_persistent_id("scrim"), Sense::click())
        .clicked()
        && ui.input(|i| i.pointer.interact_pos().is_some_and(|p| !r.contains(p)))
}
pub(super) fn heading(ui: &mut Ui, c: Colors, title: &str) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
    line(
        ui,
        Rect::from_min_max(r.min, r.max - vec2(44., 0.)),
        title,
        bold(19.),
        c.text,
    );
    let close = Rect::from_center_size(pos2(r.right() - 20., r.center().y), Vec2::splat(40.));
    icon_button(ui, close, "Close", "\u{e5cd}", c.muted, c.glass, c.border).clicked()
}
fn exollmai(app: &mut Native, ui: &mut Ui, c: Colors) {
    models(app, ui, c, false);
    if app.view.page != Page::ExoLlmAI {
        return;
    }
    if row(ui, c, "Local instance", "\u{e30a}", false) {
        command(app, "/models exollmai");
        return;
    }
    ui.add_space(8.);
    ui.label(RichText::new("Hosted instance").font(medium(15.)));
    ui.label(
        RichText::new("Enter the server URL only. If a key is needed, you’ll be asked separately.")
            .color(c.muted),
    );
    ui.add(
        TextEdit::singleline(&mut app.view.provider_url)
            .hint_text("https://example.org")
            .desired_width(ui.available_width())
            .char_limit(512),
    );
    let url = app.view.provider_url.trim();
    let valid = !url.contains(char::is_whitespace)
        && !url.contains(['@', '?', '#', '\\'])
        && reqwest::Url::parse(url).is_ok_and(|u| u.scheme() == "https" && u.host().is_some());
    if !valid && !url.is_empty() {
        ui.label("Enter an HTTPS server URL without credentials or a query.");
    }
    if ui
        .add_enabled_ui(valid, |ui| row(ui, c, "Connect", "\u{e5c8}", false))
        .inner
    {
        let cmd = format!("/models exollmai {url}");
        command(app, &cmd);
    }
}
pub(super) fn providers(app: &mut Native, ui: &mut Ui, c: Colors) {
    if row(ui, c, "Exocore", "\u{e65f}", false) {
        app.view.model_query.clear();
        app.view.page = Page::Exocore;
    }
    if row(ui, c, "ExoLlmAI", "\u{e3a1}", false) {
        app.view.model_query.clear();
        app.view.page = Page::ExoLlmAI;
    }
}
fn models(app: &mut Native, ui: &mut Ui, c: Colors, core: bool) {
    if row(ui, c, "All providers", "\u{e5c4}", false) {
        app.view.page = Page::Quick;
        return;
    }
    if !core {
        ui.add(
            TextEdit::singleline(&mut app.view.model_query)
                .hint_text("Search models")
                .desired_width(ui.available_width())
                .char_limit(128),
        );
        if row(ui, c, "Manage models and providers", "\u{e8b8}", false) {
            if app.dispatch(json!({"op":"prompt","text":"/models"})) {
                app.view.page = Page::Chat;
            }
            return;
        }
    }
    let query = app.view.model_query.trim().to_lowercase();
    let mut shown = false;
    let mut selected = None;
    for model in rows(app.state, "models") {
        let id = text(model, "id");
        if id.is_empty()
            || (core && id.starts_with("custom/"))
            || (!core && !id.starts_with("custom/exollmai-"))
        {
            continue;
        }
        let label = model["label"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(id);
        if !query.is_empty()
            && !display_name(label).to_lowercase().contains(&query)
            && !label.to_lowercase().contains(&query)
            && !id.to_lowercase().contains(&query)
        {
            continue;
        }
        shown = true;
        if row(
            ui,
            c,
            &display_name(label),
            "\u{e65f}",
            app.state["model"] == id,
        ) {
            selected = Some(id);
        }
    }
    if !shown && (core || !query.is_empty()) {
        ui.label(RichText::new("No matching models").color(c.muted));
    }
    if let Some(id) = selected
        && app.dispatch(json!({"op":"model","id":id}))
    {
        app.view.page = Page::Chat;
    }
}
