//! Read-only snapshot from the TUI's Settings notice. Never turn a host value into a command.
use super::*;

struct Group {
    title: &'static str,
    glyph: &'static str,
    open: bool,
    rows: Vec<(&'static str, String)>,
}

pub(super) struct Summary {
    groups: Vec<Group>,
    help: String,
}

impl Summary {
    pub(super) fn parse(body: &str) -> Option<Self> {
        let mut lines = body.lines();
        if lines.next()?.trim() != "Settings" {
            return None;
        }
        let mut groups = [
            ("Agent", "\u{e65f}"),
            ("Subagents", "\u{f06c}"),
            ("Terminal appearance", "\u{e40a}"),
            ("Storage & services", "\u{e322}"),
        ]
        .map(|(title, glyph)| Group {
            title,
            glyph,
            open: title == "Agent",
            rows: vec![],
        });
        for line in lines.by_ref().take_while(|s| !s.trim().is_empty()) {
            let (key, raw) = line.trim().split_once(char::is_whitespace)?;
            let raw = raw.trim();
            let (index, label) = match key {
                "accessMode" => (0, "Permissions"),
                "model" => (0, "Model"),
                "contextLimit" => (0, "Context limit"),
                "autoWebSearch" => (0, "Auto web search"),
                "subagentCount" => (1, "Agent count"),
                "subagentEnabled" => (1, "Enabled"),
                "showTokens" => (2, "Show tokens"),
                "mascot" => (2, "Mascot"),
                "reducedMotion" => (2, "Reduced motion"),
                "animationSpeed" => (2, "Animation speed"),
                "syntaxTheme" => (2, "Syntax theme"),
                "highlightColor" => (2, "Highlight"),
                "retentionDays" => (3, "Session retention"),
                "webServerPort" => (3, "Server port"),
                "exocoreApiKey" => (3, "Exocore API key"),
                _ => return None,
            };
            let value = match (key, raw) {
                (_, "(empty)" | "(unset)" | "") => "Not set".into(),
                ("exocoreApiKey", _) => "Configured".into(),
                ("model", _) => display_name(raw),
                ("retentionDays", "0") => "Keep all".into(),
                ("retentionDays", "1") => "1 day".into(),
                ("retentionDays", _) => format!("{raw} days"),
                ("animationSpeed", _) => format!("{raw}%"),
                ("mascot", "hd") => "HD".into(),
                (_, "ON") => "On".into(),
                (_, "OFF") => "Off".into(),
                (_, "auto") => "Automatic".into(),
                _ => raw.to_owned(),
            };
            groups[index].rows.push((label, value));
        }
        if groups[0].rows.is_empty() {
            return None;
        }
        let help = lines.collect::<Vec<_>>().join("\n");
        let groups = groups.into_iter().filter(|g| !g.rows.is_empty()).collect();
        Some(Self { groups, help })
    }

    pub(super) fn toggle_all(&mut self, ui: &Ui, c: Colors, r: Rect) {
        let all_open = self.groups.iter().all(|group| group.open);
        let action = if all_open {
            "Collapse all"
        } else {
            "Expand all"
        };
        if button(ui, r, action, C::TRANSPARENT, C::TRANSPARENT, 12).clicked() {
            for group in &mut self.groups {
                group.open = !all_open;
            }
        }
        center_text(ui, r, action, medium(12.), c.accent);
    }

    pub(super) fn paint(&mut self, ui: &mut Ui, c: Colors) {
        ui.spacing_mut().item_spacing.y = 7.;
        for group in &mut self.groups {
            Frame::new()
                .fill(c.glass)
                .corner_radius(14)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 0.;
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
                    if button(
                        ui,
                        r.expand(4.),
                        group.title,
                        C::TRANSPARENT,
                        C::TRANSPARENT,
                        10,
                    )
                    .clicked()
                    {
                        group.open = !group.open;
                    }
                    let glyph =
                        Rect::from_center_size(r.left_center() + vec2(12., 0.), Vec2::splat(24.));
                    icon(ui, glyph, group.glyph, 18., c.accent);
                    let mut title = left_pad(r, 32.);
                    title.max.x -= 24.;
                    line(ui, title, group.title, medium(14.), c.text);
                    icon(
                        ui,
                        Rect::from_center_size(r.right_center() - vec2(11., 0.), Vec2::splat(22.)),
                        if group.open { "\u{e5ce}" } else { "\u{e5cf}" },
                        20.,
                        c.muted,
                    );
                    if group.open {
                        for (name, value) in &group.rows {
                            setting(ui, c, name, value);
                        }
                    }
                });
        }
        if !self.help.is_empty() {
            ui.collapsing("Terminal shortcuts", |ui| {
                ui.add(
                    egui::Label::new(RichText::new(&self.help).font(font(13.)).color(c.muted))
                        .wrap()
                        .selectable(true),
                );
            });
        }
    }
}

fn setting(ui: &mut Ui, c: Colors, label: &str, value: &str) {
    let w = ui.available_width();
    let size = |text: &str, font| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font, c.text)
            .size()
            .x
    };
    let title_width = size(label, font(13.));
    let badge = matches!(
        value,
        "On" | "Off" | "Full access" | "Read only" | "Workspace" | "Ask"
    );
    let value_width = size(value, medium(13.)) + if badge { 20. } else { 0. };
    let stacked = title_width + value_width + 22. > w;
    let (r, _) = ui.allocate_exact_size(vec2(w, if stacked { 26. } else { 33. }), Sense::hover());
    ui.painter().hline(
        r.left()..=r.right(),
        r.top(),
        Stroke::new(1., mix(c.glass, c.text, 0.075)),
    );
    line(ui, left_pad(r, 4.), label, font(13.), c.muted);
    if stacked {
        ui.add(
            egui::Label::new(RichText::new(value).font(medium(13.)).color(c.text))
                .wrap()
                .selectable(true),
        );
        ui.add_space(6.);
    } else if badge {
        let color = match value {
            "Full access" => c.error,
            "Off" => c.muted,
            _ => c.accent,
        };
        let pill = Rect::from_center_size(
            r.right_center() - vec2(value_width / 2., 0.),
            vec2(value_width, 23.),
        );
        ui.painter()
            .rect_filled(pill, 12, mix(c.glass, color, 0.12));
        center_text(ui, pill, value, medium(13.), color);
    } else {
        let rect = left_pad(r, w - value_width - 5.);
        let mut cell = child(ui, rect, label);
        cell.add_space(8.);
        cell.add(
            egui::Label::new(RichText::new(value).font(medium(13.)).color(c.text)).selectable(true),
        );
    }
}
