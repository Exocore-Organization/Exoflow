//! Local navigation over the terminal's authenticated snapshot. Only explicit
//! selections send commands. Opening a menu never starts a provider request.
use super::*;

pub(super) fn quick(app: &mut Native, ui: &mut Ui, c: Colors, screen: Rect) {
    let active = text(app.state, "model");
    const QUICK_MODELS: usize = 4;
    let mut choices = Vec::with_capacity(QUICK_MODELS);
    if !active.is_empty() {
        choices.push((active, model_label(app.state)));
    }
    for item in rows(app.state, "models") {
        let id = text(item, "id");
        if choices.len() == QUICK_MODELS {
            break;
        }
        if !id.is_empty() && !choices.iter().any(|(value, _)| *value == id) {
            let label = text(item, "label");
            choices.push((id, if label.is_empty() { id } else { label }));
        }
    }
    let height = 24. + choices.len() as f32 * 44. + 8. + 5. * 44.;
    let r = Rect::from_min_size(
        pos2(
            screen.center().x - (screen.width() - 24.).min(344.) / 2.,
            screen.top() + 8.,
        ),
        vec2(
            (screen.width() - 24.).min(344.),
            height.min(screen.height() - 16.),
        ),
    );
    if panels::shade(ui, screen, r) {
        app.view.page = Page::Chat;
        return;
    }
    let fill = mix(c.glass, c.text, 0.02);
    ui.painter().rect_filled(r, 21, fill);
    let mut inner = child(ui, r.shrink(12.), "quick");
    ScrollArea::vertical()
        .id_salt("quick-list")
        .auto_shrink([false, false])
        .show(&mut inner, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            for (id, name) in choices {
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
                let selected = active == id;
                if button(
                    ui,
                    r.shrink2(vec2(0., 2.)),
                    id,
                    if selected {
                        mix(fill, c.accent, 0.17)
                    } else {
                        C::TRANSPARENT
                    },
                    C::TRANSPARENT,
                    12,
                )
                .clicked()
                    && (selected || app.dispatch(json!({"op":"model","id":id})))
                {
                    app.view.page = Page::Chat;
                }
                line(
                    ui,
                    Rect::from_min_max(r.min + vec2(16., 0.), r.max - vec2(44., 0.)),
                    &display_name(name),
                    medium(15.),
                    c.text,
                );
                if selected {
                    icon(
                        ui,
                        Rect::from_center_size(r.right_center() - vec2(28., 0.), Vec2::splat(24.)),
                        "\u{e5ca}",
                        19.,
                        c.accent,
                    );
                }
            }
            ui.add_space(8.);
            let plan = app.state["plan"] == true;
            for (glyph, label, cmd, value) in [
                ("\u{e65f}", "More models", "/models", ""),
                ("\u{f06c}", "Subagents", "/subagents", ""),
                (
                    "\u{e3a1}",
                    "Thinking",
                    "/thinking",
                    if app.state["thinking"] == false {
                        "Off"
                    } else {
                        "On"
                    },
                ),
                ("\u{ea0b}", "Reasoning effort", "/effort", ""),
                ("\u{e8d4}", "Mode", "", if plan { "Plan" } else { "Agent" }),
            ] {
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
                let r = row.shrink2(vec2(10., 0.));
                ui.painter()
                    .hline(r.x_range(), r.top(), Stroke::new(1., c.border));
                if button(ui, row, label, C::TRANSPARENT, C::TRANSPARENT, 18).clicked() {
                    if !cmd.is_empty() {
                        command(app, cmd)
                    } else if app.dispatch(json!({"op":"mode","plan":!plan})) {
                        app.view.page = Page::Chat;
                    }
                }
                icon(
                    ui,
                    Rect::from_center_size(r.left_center() + vec2(10., 0.), Vec2::splat(20.)),
                    glyph,
                    17.,
                    c.muted,
                );
                let mut left = left_pad(r, 30.);
                left.max.x -= if value.is_empty() { 30. } else { 98. };
                line(ui, left, label, medium(15.), c.text);
                ui.painter().text(
                    r.right_center() - vec2(27., 0.),
                    Align2::RIGHT_CENTER,
                    value,
                    font(14.),
                    c.muted,
                );
                icon(
                    ui,
                    Rect::from_center_size(r.right_center() - vec2(10., 0.), Vec2::splat(22.)),
                    if cmd.is_empty() {
                        "\u{e8d4}"
                    } else {
                        "\u{e5cc}"
                    },
                    21.,
                    c.muted,
                );
            }
        });
}

pub(super) fn page(app: &mut Native, ui: &mut Ui, c: Colors, page: Page) {
    let screen = ui.max_rect();
    ui.painter().rect_filled(
        screen,
        if screen == ui.ctx().content_rect() {
            0
        } else {
            24
        },
        c.base,
    );
    let bar = section(screen, 0., 60.).shrink2(vec2(8., 0.));
    let left = Rect::from_center_size(bar.left_center() + vec2(22., 0.), Vec2::splat(44.));
    let right = Rect::from_center_size(bar.right_center() - vec2(22., 0.), Vec2::splat(44.));
    let settings = page == Page::Settings;
    if icon_button(ui, left, "Back", "\u{e5c4}", c.text, c.glass, c.border).clicked() {
        app.view.page = match page {
            Page::Notebook if app.view.notebook.back() => Page::Notebook,
            Page::Appearance | Page::Updates => Page::Settings,
            _ if !settings && std::mem::take(&mut app.view.from_settings) => Page::Settings,
            Page::Settings if app.view.portrait => Page::Drawer,
            _ => Page::Chat,
        };
    }
    let title = match page {
        Page::Appearance => "Theme",
        Page::Pets => "Pets",
        Page::Updates => "About ExoFlow",
        Page::Syntax => "Syntax",
        Page::Memory => "Memory",
        Page::Notebook => "Notebook",
        Page::Devices => "Remote devices",
        Page::Usage => "Usage",
        _ => "Settings",
    };
    if page != Page::Usage {
        center_text(ui, bar, title, bold(16.), c.text);
    }
    if icon_button(ui, right, "Close", "\u{e5cd}", c.text, c.glass, c.border).clicked() {
        app.view.page = Page::Chat;
    }
    let mut bounds = screen.shrink2(vec2(14., 0.));
    bounds.min.y = bar.bottom();
    if !bounds.is_positive() {
        return;
    }
    let mut content = child(ui, bounds, "page");
    match page {
        Page::Syntax => return syntax::picker(app, &mut content, c),
        Page::Notebook => return app.view.notebook.show(&mut content, c),
        Page::Memory => return app.view.memory.show(&mut content, c),
        Page::Devices => return devices::show(app, &mut content, c),
        _ => {}
    }
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .id_salt((title, settings && !app.view.settings_query.is_empty()))
        .show(&mut content, |ui| {
            match page {
                Page::Appearance => settings::theme(app, ui, c),
                Page::Pets => fox::settings(app, ui, c),
                Page::Updates => updates::show(app, ui, c),
                Page::Settings => settings::show(app, ui, c),
                _ => {
                    ui.spacing_mut().item_spacing.y = 0.;
                    usage(app, ui, c);
                }
            }
            ui.add_space(18.);
        });
}

fn caption(ui: &mut Ui, c: Colors, label: &str) {
    ui.add_space(14.);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
    line(ui, left_pad(r, 8.), label, medium(13.), c.muted);
}

fn usage(app: &mut Native, ui: &mut Ui, c: Colors) {
    let block = |ui: &mut Ui, h| {
        ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
            .0
    };
    let heading = block(ui, 38.);
    line(ui, left_pad(heading, 4.), "Usage", bold(26.), c.text);
    let conversation = text(app.state, "title");
    let subtitle = block(ui, 24.);
    line(
        ui,
        left_pad(subtitle, 4.),
        if conversation.trim().is_empty() {
            "Current conversation"
        } else {
            conversation
        },
        font(14.),
        c.muted,
    );
    ui.add_space(14.);
    let card = block(ui, 134.);
    ui.painter().rect(
        card,
        20,
        mix(c.surface, c.accent, 0.055),
        Stroke::new(1., c.border),
        egui::StrokeKind::Inside,
    );
    let context = app.state["context"].as_u64().map(|n| n.min(100));
    let tokens = app.state["tokens"]
        .as_u64()
        .map_or_else(|| "Unavailable".into(), |n| n.to_string());
    let mut inner = card.shrink(18.);
    let track = mix(c.surface, c.text, 0.125);
    if card.width() >= 280. {
        let center = inner.right_center() - vec2(46., 0.);
        inner.max.x = center.x - 58.;
        ui.painter()
            .circle_stroke(center, 39., Stroke::new(8., track));
        if let Some(n) = context.filter(|&v| v > 0) {
            let arc = (0..=72)
                .map(|i| {
                    let t = std::f32::consts::TAU * (i as f32 * n as f32 / 7200. - 0.25);
                    center + vec2(t.cos(), t.sin()) * 39.
                })
                .collect();
            ui.painter()
                .add(egui::Shape::line(arc, Stroke::new(8., c.accent)));
        }
        let pct = context.map_or_else(|| "—".to_owned(), |n| format!("~{n}%"));
        center_text(
            ui,
            Rect::from_center_size(center, vec2(68., 30.)),
            &pct,
            bold(18.),
            c.text,
        );
    } else if let Some(n) = context {
        let mut bar = section(inner, 98., 5.);
        ui.painter().rect_filled(bar, 3, track);
        bar.max.x = bar.left() + bar.width() * n as f32 / 100.;
        if n > 0 {
            ui.painter().rect_filled(bar, 3, c.accent);
        }
    }
    line(
        ui,
        section(inner, 0., 21.),
        "Total tokens",
        medium(13.),
        c.muted,
    );
    line(
        ui,
        section(inner, 21., 46.),
        &tokens,
        bold(if tokens.len() > 8 { 21. } else { 32. }),
        c.text,
    );
    let label = context.map_or_else(
        || "Context unavailable".into(),
        |n| format!("Context used   ~{n}%"),
    );
    line(ui, section(inner, 68., 23.), &label, font(14.), c.text);
    caption(ui, c, "Active model");
    let model = block(ui, 72.);
    if button(ui, model, "View models", c.surface, c.border, 16).clicked() {
        command(app, "/models");
    }
    let mut label = model.shrink2(vec2(14., 0.));
    if model.width() >= 295. {
        let mark = Rect::from_center_size(label.left_center() + vec2(18., 0.), Vec2::splat(36.));
        ui.painter()
            .rect_filled(mark, 12, mix(c.surface, c.accent, 0.13));
        icon(ui, mark, "\u{e322}", 20., c.text);
        label.min.x += 48.;
    }
    label.max.x -= 20.;
    line(
        ui,
        section(label, 12., 24.),
        &display_name(model_label(app.state)),
        medium(16.),
        c.text,
    );
    line(
        ui,
        section(label, 37., 21.),
        if app.state["plan"] == true {
            "Plan mode"
        } else {
            "Agent mode"
        },
        font(13.),
        c.muted,
    );
    icon(
        ui,
        Rect::from_center_size(model.right_center() - vec2(20., 0.), Vec2::splat(24.)),
        "\u{e5cc}",
        20.,
        c.muted,
    );
    ui.add_space(12.);
    let stacked = ui.available_width() < 254.;
    let actions = block(ui, if stacked { 96. } else { 44. });
    for (i, (label, cmd)) in [("Usage details", "/usage"), ("Context", "/context")]
        .into_iter()
        .enumerate()
    {
        let w = (actions.width() - 8.) * 0.5;
        let target = if stacked {
            section(actions, i as f32 * 52., 44.)
        } else {
            Rect::from_min_size(actions.min + vec2(i as f32 * (w + 8.), 0.), vec2(w, 44.))
        };
        if button(ui, target, label, c.glass, c.border, 14).clicked()
            && app.dispatch(json!({"op":"prompt","text":cmd}))
        {
            app.view.page = Page::Chat;
        }
        center_text(ui, target, label, medium(14.), c.text);
    }
    ui.add_space(14.);
    ui.label(RichText::new("Context estimates how much of this chat fits in the model window. Account limits are separate.").font(font(13.)).color(c.muted));
}
