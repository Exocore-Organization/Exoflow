//! App settings. Profile choices stay local. Shared chat options are acknowledged by the host.
use super::*;

fn section_title(ui: &mut Ui, c: Colors, title: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
    line(
        ui,
        left_pad(r.translate(vec2(0., 5.)), 8.),
        title,
        medium(14.),
        c.muted,
    );
}

fn card(ui: &mut Ui, c: Colors, f: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(c.surface)
        .stroke(Stroke::new(1., mix(c.surface, c.text, 0.105)))
        .corner_radius(21)
        .inner_margin(6)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.;
            f(ui)
        });
}

fn tint(c: Colors, group: &str) -> C {
    let pair = match group {
        "Capabilities" => (0xf3c684, 0x95510b),
        "Appearance" => (0xc9b5ff, 0x6542a5),
        "General" => (0xa3d9b3, 0x266344),
        _ => (0xa5d2ff, 0x255b99),
    };
    hex(if c.dark { pair.0 } else { pair.1 })
}

fn badge(ui: &Ui, c: Colors, glyph: &str, color: C, r: Rect, style: u8) {
    let p = ui.painter();
    let shape = match style {
        1 => 10,
        _ => 28,
    };
    let bg = mix(c.surface, color, if c.dark { 0.16 } else { 0.14 });
    p.rect_filled(r, shape, bg);
    if style == 2 {
        p.rect_stroke(
            r,
            shape,
            Stroke::new(1., mix(bg, color, 0.48)),
            egui::StrokeKind::Inside,
        );
        p.rect_filled(
            Rect::from_center_size(
                r.center() - vec2(0., r.height() * 0.26),
                r.size() * vec2(0.72, 0.32),
            ),
            20,
            C::from_white_alpha(29),
        );
    }
    icon(ui, r, glyph, r.width() * 0.6, color);
}

pub(super) fn switch(ui: &mut Ui, r: Rect, c: Colors, on: bool) {
    let track = Rect::from_center_size(r.right_center() - vec2(32., 0.), vec2(48., 29.));
    ui.painter().rect_filled(
        track,
        16,
        if on {
            c.accent
        } else {
            mix(c.surface, c.text, 0.24)
        },
    );
    let dot = Rect::from_center_size(
        track.center() + vec2(if on { 9.5 } else { -9.5 }, 0.),
        Vec2::splat(23.),
    );
    ui.painter()
        .circle_filled(dot.center(), 11.5, if on { c.on_accent } else { c.surface });
    if on {
        icon(ui, dot, "\u{e5ca}", 15., c.accent);
    }
}

pub(super) fn segments(ui: &mut Ui, c: Colors, labels: &[&str], selected: usize) -> Option<usize> {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.), Sense::hover());
    ui.painter()
        .rect_filled(r, 22, mix(c.surface, c.text, 0.07));
    let inner = r.shrink(3.);
    let w = inner.width() / labels.len() as f32;
    let mut pick = None;
    for (i, &name) in labels.iter().enumerate() {
        let active = i == selected;
        let tile = Rect::from_min_size(inner.min + vec2(w * i as f32, 0.), vec2(w, inner.height()));
        let bg = if active {
            mix(c.surface, c.accent, 0.24)
        } else {
            C::TRANSPARENT
        };
        if button(ui, tile, name, bg, C::TRANSPARENT, 18).clicked() {
            pick = Some(i)
        }
        let sz = (w * 1.6 / name.len() as f32).clamp(10., 13.5);
        center_text(
            ui,
            tile,
            name,
            if active { medium(sz) } else { font(sz) },
            if active { c.text } else { c.muted },
        );
    }
    pick
}

fn profile(ui: &mut Ui, app: &mut Native, c: Colors) {
    card(ui, c, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 76.), Sense::hover());
        let user = text(app.state, "username");
        if button(ui, r, "Chat history", C::TRANSPARENT, C::TRANSPARENT, 15).clicked() {
            command(app, "/convo");
        }
        let color = tint(c, "AI");
        let center = r.left_center() + vec2(35., 0.);
        ui.painter()
            .circle_filled(center, 25., mix(c.surface, color, 0.19));
        let initial = user
            .chars()
            .next()
            .unwrap_or('E')
            .to_uppercase()
            .to_string();
        center_text(
            ui,
            Rect::from_center_size(center, Vec2::splat(44.)),
            &initial,
            bold(21.),
            color,
        );
        let text_rect = Rect::from_min_max(r.min + vec2(74., 0.), r.max - vec2(30., 0.));
        line(ui, section(text_rect, 12., 26.), user, bold(18.), c.text);
        line(
            ui,
            section(text_rect, 39., 22.),
            "Chat history",
            font(14.),
            c.muted,
        );
        chevron(ui, r, c);
        ui.painter().hline(
            r.left() + 12. ..=r.right() - 12.,
            r.bottom(),
            Stroke::new(1., mix(c.surface, c.text, 0.12)),
        );
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
        if button(ui, r, "Local engine", C::TRANSPARENT, C::TRANSPARENT, 14).clicked() {
            app.view.from_settings = true;
            app.view.page = Page::Runtime;
        }
        // This page is only reachable through an authenticated state.
        ui.painter().circle_filled(
            r.left_center() + vec2(35., 0.),
            4.,
            hex(if c.dark { 0x88d9b0 } else { 0x167744 }),
        );
        line(
            ui,
            Rect::from_min_max(r.min + vec2(74., 0.), r.max - vec2(26., 0.)),
            "Local engine  ·  Running",
            font(13.5),
            c.muted,
        );
        chevron(ui, r, c);
    });
}
fn chevron(ui: &Ui, r: Rect, c: Colors) {
    icon(
        ui,
        Rect::from_center_size(r.right_center() - vec2(15., 0.), Vec2::splat(22.)),
        "\u{e5cc}",
        21.,
        c.muted,
    );
}

pub(super) fn show(app: &mut Native, ui: &mut Ui, c: Colors) {
    ui.spacing_mut().item_spacing.y = 0.;
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
    ui.painter()
        .rect_filled(r, 24, mix(c.surface, c.text, 0.06));
    icon(
        ui,
        Rect::from_center_size(r.left_center() + vec2(22., 0.), Vec2::splat(24.)),
        "\u{e8b6}",
        22.,
        c.muted,
    );
    let mut field = child(ui, r.shrink2(vec2(42., 5.)), "settings-query");
    field.add(
        TextEdit::singleline(&mut app.view.settings_query)
            .frame(Frame::NONE)
            .hint_text("Search settings")
            .char_limit(100)
            .desired_width(field.available_width()),
    );
    if !app.view.settings_query.is_empty()
        && icon_button(
            ui,
            Rect::from_center_size(r.right_center() - vec2(20., 0.), Vec2::splat(32.)),
            "Clear search",
            "\u{e5cd}",
            c.muted,
            C::TRANSPARENT,
            C::TRANSPARENT,
        )
        .clicked()
    {
        app.view.settings_query.clear();
    }
    let q = app.view.settings_query.trim().to_lowercase();
    let model = display_name(model_label(app.state));
    let mut mobile = app.state["mobileUi"].clone();
    if !mobile.is_object() {
        mobile = json!({});
    }
    let mode = match text(&mobile, "themeChoice") {
        "light" => "Light",
        "dark" => "Dark",
        _ => "System",
    };
    let palette = app.view.prefs.palette_name();
    let theme = format!("{palette} · {mode}");
    let original = mobile.clone();
    let style = app.view.prefs.icons;
    let mut any = false;
    if q.is_empty()
        || [
            "local engine",
            "runtime & connections",
            "background running",
            "chat history",
            text(app.state, "username"),
        ]
        .iter()
        .any(|v| v.to_lowercase().contains(&q))
    {
        ui.add_space(16.);
        profile(ui, app, c);
        any = true;
    }
    for (group, entries) in [
        (
            "AI",
            &[
                ("Models", "\u{e65f}", model.as_str(), "/models"),
                (
                    "Tool permissions",
                    "\u{e897}",
                    text(app.state, "access"),
                    "/access",
                ),
                (
                    "Reasoning effort",
                    "\u{e90f}",
                    text(&app.state["effort"], "selected"),
                    "/effort",
                ),
                ("Thinking", "\u{e3a1}", "", "/thinking"),
            ][..],
        ),
        (
            "Capabilities",
            &[
                ("Skills & plugins", "\u{e9f4}", "", "/plugins"),
                ("Notebook", "\u{e865}", "", "notebook"),
                ("Memory", "\u{e322}", "", "/memory"),
                ("Remote devices", "\u{e30a}", "", "/devices"),
                ("Subagents", "\u{f06c}", "", "/subagents"),
                ("Tasks", "\u{e2e6}", "", "/tasks"),
            ][..],
        ),
        (
            "Appearance",
            &[
                ("Theme", "\u{e3ae}", theme.as_str(), "/theme"),
                ("Syntax", "\u{e86f}", syntax::name(c.syntax), "/syntax"),
                ("Chat text size", "\u{e245}", "", "size"),
                (
                    "Collapse completed steps",
                    "\u{e5ce}",
                    "",
                    "collapseStepsWhenDone",
                ),
                (
                    "Pets",
                    "\u{e91d}",
                    if c.pet { fox::name(app.view) } else { "Off" },
                    "pets",
                ),
            ][..],
        ),
        (
            "General",
            &[
                ("Usage", "\u{e24b}", "", "/usage"),
                ("Context window", "\u{e322}", "", "/context"),
                ("Settings and defaults", "\u{e8b8}", "", "/settings"),
                (
                    "About ExoFlow",
                    "\u{e88e}",
                    env!("CARGO_PKG_VERSION"),
                    "updates",
                ),
                ("Reset application", "\u{e872}", "", "/reset"),
            ][..],
        ),
    ] {
        let visible: Vec<_> = entries
            .iter()
            .filter(|(label, _, hint, op)| {
                [group, label, hint, op]
                    .iter()
                    .any(|s| s.to_lowercase().contains(&q))
            })
            .collect();
        if visible.is_empty() {
            continue;
        }
        any = true;
        section_title(ui, c, group);
        card(ui, c, |ui| {
            for &&(name, glyph, hint, op) in &visible {
                let toggle = op == "collapseStepsWhenDone";
                let has_value = !hint.is_empty();
                let w = ui.available_width();
                let title = ui.painter().layout_no_wrap(name.into(), font(15.), c.text);
                let max = w - 56. - if toggle { 66. } else { 33. };
                let stacked = has_value && max - title.size().x < 80.;
                let h = if stacked || (toggle && title.size().x > max) {
                    67.
                } else {
                    54.
                };
                let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                let enabled = op != "size";
                let clicked =
                    enabled && button(ui, r, name, C::TRANSPARENT, C::TRANSPARENT, 14).clicked();
                let color = if op == "/reset" {
                    c.error
                } else {
                    tint(c, group)
                };
                badge(
                    ui,
                    c,
                    glyph,
                    color,
                    Rect::from_center_size(r.left_center() + vec2(25., 0.), Vec2::splat(33.)),
                    style,
                );
                let area = Rect::from_min_size(r.min + vec2(54., 0.), vec2(max.max(5.), h));
                let fg = if op == "/reset" { c.error } else { c.text };
                if toggle && title.size().x > max {
                    let g = ui.painter().layout(name.into(), font(14.), fg, max);
                    ui.painter()
                        .galley(area.left_center() - vec2(0., g.size().y / 2.), g, fg);
                } else if stacked {
                    line(ui, section(area, 9., 24.), name, font(15.), fg);
                    line(ui, section(area, 33., 22.), hint, font(13.), c.muted);
                } else {
                    line(ui, area, name, font(15.), fg);
                    if has_value {
                        let rest = left_pad(area, title.size().x + 9.);
                        let mut job = egui::text::LayoutJob::simple_singleline(
                            hint.into(),
                            font(13.5),
                            c.muted,
                        );
                        job.wrap = egui::text::TextWrapping::truncate_at_width(rest.width());
                        let galley = ui.painter().layout_job(job);
                        ui.painter().galley(
                            rest.right_center() - galley.size() * vec2(1., 0.5),
                            galley,
                            c.muted,
                        );
                    }
                }
                if toggle {
                    let on = mobile[op].as_bool().unwrap_or(true);
                    switch(ui, r, c, on);
                    if clicked {
                        mobile[op] = json!(!on);
                    }
                } else if op == "size" {
                    let cur = mobile["chatTextSize"].as_u64().unwrap_or(1) as usize;
                    if let Some(i) =
                        segments(ui, c, &["Small", "Standard", "Large", "Largest"], cur)
                    {
                        mobile["chatTextSize"] = json!(i);
                    }
                    ui.add_space(9.);
                } else {
                    chevron(ui, r, c);
                    if clicked {
                        match op {
                            "notebook" => {
                                app.view.notebook.refresh();
                                app.view.page = Page::Notebook;
                            }
                            "pets" => app.view.page = Page::Pets,
                            "updates" => app.view.page = Page::Updates,
                            "/settings" => {
                                if app.dispatch(json!({"op":"prompt","text":op})) {
                                    app.view.page = Page::Chat;
                                }
                            }
                            _ => command(app, op),
                        }
                        app.view.from_settings = app.view.page != Page::Chat;
                    }
                }
            }
        });
    }
    if !any {
        section_title(ui, c, "No matching settings");
    }
    if mobile != original {
        app.dispatch(json!({"op":"preferences","mobileUi":mobile}));
    }
}

fn miniature(ui: &Ui, r: Rect, dark: bool, ink: C) {
    let p = ui.painter();
    let (bg, fg) = if dark {
        (hex(0x171a24), hex(0x535964))
    } else {
        (hex(0xf2f4fd), hex(0xbcc2d1))
    };
    let panel = mix(bg, ink, 0.17);
    p.rect_filled(r, 12, bg);
    p.rect_stroke(
        r,
        12,
        Stroke::new(1., mix(bg, fg, 0.35)),
        egui::StrokeKind::Inside,
    );
    let bar = |x, y, w, h, fill| {
        p.rect_filled(
            Rect::from_min_size(r.min + r.size() * vec2(x, y), r.size() * vec2(w, h)),
            6,
            fill,
        );
    };
    bar(0.27, 0.07, 0.46, 0.07, panel);
    bar(0.46, 0.24, 0.42, 0.12, panel);
    bar(0.56, 0.285, 0.21, 0.028, fg);
    for (i, w) in [0.62, 0.78, 0.49].into_iter().enumerate() {
        bar(0.10, 0.46 + i as f32 * 0.075, w, 0.035, fg);
    }
    bar(0.07, 0.81, 0.86, 0.13, panel);
    p.circle_filled(r.min + r.size() * vec2(0.82, 0.876), 4., ink);
}

pub(super) fn theme(app: &mut Native, ui: &mut Ui, c: Colors) {
    let mut prefs = app.state["mobileUi"].clone();
    if !prefs.is_object() {
        prefs = json!({});
    }
    let previous = prefs.clone();
    ui.spacing_mut().item_spacing.y = 0.;
    section_title(ui, c, "Light and dark");
    card(ui, c, |ui| {
        ui.add_space(10.);
        ui.columns(3, |cols| {
            for (i, name) in ["Light", "Dark", "System"].iter().enumerate() {
                let ui = &mut cols[i];
                let key = ["light", "dark", "auto"][i];
                let selected = prefs["themeChoice"].as_str().unwrap_or("auto") == key;
                let w = ui.available_width();
                let h = (w * 1.12).clamp(64., 126.);
                let (r, _) = ui.allocate_exact_size(vec2(w, h + 37.), Sense::hover());
                if button(ui, r, name, C::TRANSPARENT, C::TRANSPARENT, 12).clicked() {
                    prefs["themeChoice"] = json!(key);
                }
                let image = section(r, 3., h).shrink2(vec2(7., 4.));
                if selected {
                    ui.painter().rect_stroke(
                        image.expand(4.),
                        16,
                        Stroke::new(2., c.accent),
                        egui::StrokeKind::Outside,
                    );
                }
                miniature(
                    ui,
                    image,
                    i == 1,
                    app.view.prefs.swatch(app.view.prefs.color as usize, i == 1),
                );
                if i == 2 {
                    let mut half = child(
                        ui,
                        Rect::from_min_max(image.center_top(), image.max),
                        "half",
                    );
                    half.set_clip_rect(half.clip_rect().intersect(ui.clip_rect()));
                    miniature(
                        &half,
                        image,
                        true,
                        app.view.prefs.swatch(app.view.prefs.color as usize, true),
                    );
                }
                center_text(
                    ui,
                    section(r, h + 8., 26.),
                    name,
                    medium(13.),
                    if selected { c.accent } else { c.muted },
                );
            }
        });
    });
    section_title(ui, c, "Colors");
    card(ui, c, |ui| {
        let p = &mut app.view.prefs;
        let count = if ui.available_width() < 416. { 4 } else { 8 };
        for row in 0..8 / count {
            ui.columns(count, |cols| {
                for (i, ui) in cols.iter_mut().enumerate() {
                    let idx = row * count + i;
                    let label = appearance::PALETTE[idx].0;
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 67.), Sense::hover());
                    if button(ui, r, label, C::TRANSPARENT, C::TRANSPARENT, 12).clicked() {
                        p.choose(idx as u8, p.icons, p.custom);
                    }
                    let point = r.center_top() + vec2(0., 24.);
                    let swatch = p.swatch(idx, c.dark);
                    ui.painter().circle_filled(point, 14., swatch);
                    if idx == 7 {
                        icon(
                            ui,
                            Rect::from_center_size(point, Vec2::splat(22.)),
                            "\u{e3c9}",
                            15.,
                            if swatch.r() as u16 + swatch.g() as u16 + swatch.b() as u16 > 395 {
                                C::BLACK
                            } else {
                                C::WHITE
                            },
                        );
                    }
                    let active = idx == p.color as usize;
                    if active {
                        ui.painter()
                            .circle_stroke(point, 18., Stroke::new(2., c.accent));
                    }
                    center_text(
                        ui,
                        section(r, 44., 19.),
                        label,
                        medium(12.),
                        if active { c.accent } else { c.muted },
                    );
                }
            });
        }
        if p.color == 7 {
            let mut rgb = p.swatch(7, true).to_array()[..3].try_into().unwrap();
            ui.horizontal(|ui| {
                ui.label("Custom color");
                if ui.color_edit_button_srgb(&mut rgb).changed() {
                    p.choose(
                        7,
                        p.icons,
                        Some(u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]])),
                    );
                }
                ui.monospace(format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]));
            });
        }
    });
    section_title(ui, c, "Settings icons");
    card(ui, c, |ui| {
        ui.columns(3, |cols| {
            for (i, label) in ["Round", "Square", "Glass"].iter().enumerate() {
                let ui = &mut cols[i];
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 86.), Sense::hover());
                let p = &mut app.view.prefs;
                let active = i == p.icons as usize;
                if button(
                    ui,
                    r,
                    label,
                    if active { c.glass } else { C::TRANSPARENT },
                    if active { c.accent } else { C::TRANSPARENT },
                    15,
                )
                .clicked()
                {
                    p.choose(p.color, i as u8, p.custom);
                }
                for (x, glyph, group) in [(-13., "\u{e897}", "AI"), (13., "\u{e3ae}", "Appearance")]
                {
                    badge(
                        ui,
                        c,
                        glyph,
                        tint(c, group),
                        Rect::from_center_size(r.center_top() + vec2(x, 32.), Vec2::splat(24.)),
                        i as u8,
                    );
                }
                center_text(
                    ui,
                    section(r, 54., 24.),
                    label,
                    medium(13.),
                    if active { c.accent } else { c.muted },
                );
            }
        });
    });
    ui.add_space(18.);
    appearance::chooser(app, ui, c);
    section_title(ui, c, "Terminal output");
    card(ui, c, |ui| {
        let current = prefs["shellStyle"].as_u64().unwrap_or(2).saturating_sub(1) as usize;
        if let Some(i) = segments(
            ui,
            c,
            &["Plain", "Card", "Tint", "Outline", "Square"],
            current,
        ) {
            prefs["shellStyle"] = json!(i + 1);
        }
    });
    if prefs != previous {
        app.dispatch(json!({"op":"preferences","mobileUi":prefs}));
    }
}
