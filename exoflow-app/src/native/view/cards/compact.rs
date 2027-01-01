use super::*;

fn notes(s: &str) -> Vec<Section> {
    let headings = [
        ("OBJECTIVE", "Goal"),
        ("USER REQUIREMENTS", "Requirements"),
        ("CURRENT STATE", "Context"),
        ("COMPLETED", "Progress"),
        ("DECISIONS", "Decisions"),
        ("FILES", "Files"),
        ("PENDING WORK", "Pending tasks"),
        ("NEXT MOVE", "Next actions"),
        ("BLOCKERS", "Blockers"),
        ("TEST STATUS", "Tests"),
        ("IMPORTANT CONSTRAINTS", "Constraints"),
        ("SUBAGENTS", "Subagents"),
    ];
    let mut list: Vec<Section> = vec![];
    for raw in s.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let key = raw.trim_matches(['#', '*', ':', ' ']);
        if let Some((_, title)) = headings.iter().find(|(h, _)| key.eq_ignore_ascii_case(h)) {
            list.push(Section {
                title: (*title).to_owned(),
                notes: vec![],
            });
        } else {
            if list.is_empty() {
                list.push(Section {
                    title: "Context".into(),
                    notes: vec![],
                });
            }
            let note = raw
                .strip_prefix("- ")
                .or_else(|| raw.strip_prefix("* "))
                .unwrap_or(raw);
            if !note.eq_ignore_ascii_case("none")
                && let Some(v) = list.last_mut()
            {
                v.notes.push(note.to_owned());
            }
        }
    }
    list.retain(|v| !v.notes.is_empty());
    list
}

fn reduction(before: u64, after: u64) -> Option<f64> {
    (before > 0).then(|| (1. - after as f64 / before as f64) * 100.)
}

pub(in crate::native::view) fn report(ui: &mut Ui, c: Colors, msg: &Value) {
    let before = msg["previous"].as_u64();
    let after = msg["current"].as_u64();
    card_frame(c).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(22.), Sense::hover());
            icon(ui, r, "\u{e53b}", 18., c.accent);
            ui.label(
                RichText::new("Context compacted")
                    .font(bold(17.))
                    .color(c.text),
            );
        });
        let label = if msg["automatic"] == true {
            "Automatic"
        } else {
            "Manual"
        };
        ui.label(
            RichText::new(if msg["estimated"] == true {
                format!("{label} · estimated tokens")
            } else {
                format!("{label} · tokens")
            })
            .color(c.muted)
            .font(font(13.)),
        );
        ui.separator();
        ui.columns(2, |cols| {
            for (i, (label, n)) in [("Previous", before), ("Compacted", after)]
                .into_iter()
                .enumerate()
            {
                cols[i].label(RichText::new(label).color(c.muted).font(font(13.)));
                cols[i].label(
                    RichText::new(n.map_or_else(|| "—".into(), |n| n.to_string()))
                        .font(bold(20.))
                        .color(if i == 0 { c.text } else { c.accent }),
                );
            }
        });
        if let Some((a, b)) = before.zip(after)
            && let Some(pct) = reduction(a, b)
        {
            ui.add(
                egui::ProgressBar::new((b as f32 / a as f32).min(1.))
                    .fill(c.accent)
                    .desired_height(5.),
            );
            ui.label(
                RichText::new(if pct >= 0. {
                    format!("{pct:.2}% reduction")
                } else {
                    format!("{:.2}% increase", -pct)
                })
                .color(c.muted)
                .font(medium(13.)),
            );
        }
        let list = notes(text(msg, "text"));
        if !list.is_empty() {
            ui.separator();
            sections(ui, c, &list);
        }
    });
}

pub(super) fn sections(ui: &mut Ui, c: Colors, items: &[Section]) {
    let id = ui.make_persistent_id("open-sections");
    let mut open = ui
        .data(|d| d.get_temp::<Vec<bool>>(id))
        .filter(|d| d.len() == items.len())
        .unwrap_or_else(|| {
            let mut d = vec![false; items.len()];
            if let Some(v) = d.first_mut() {
                *v = true;
            }
            d
        });
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Notes").font(bold(16.)).color(c.text));
        let all = open.iter().all(|v| *v);
        if items.len() > 1
            && ui
                .link(if all { "Collapse all" } else { "Expand all" })
                .clicked()
        {
            open.fill(!all);
        }
    });
    for (i, v) in items.iter().enumerate() {
        ui.push_id(i, |ui| {
            let width = ui.available_width();
            let show_count = width >= 255.;
            let space = if show_count { 116. } else { 64. };
            let title =
                ui.painter()
                    .layout(v.title.clone(), bold(15.), c.text, (width - space).max(1.));
            let (r, _) = ui
                .allocate_exact_size(vec2(width, (title.size().y + 16.).max(43.)), Sense::hover());
            let bg = if open[i] {
                mix(c.surface, c.accent, 0.09)
            } else {
                mix(c.surface, c.text, 0.035)
            };
            if button(ui, r, &v.title, bg, C::TRANSPARENT, 11).clicked() {
                open[i] = !open[i];
            }
            let n = Rect::from_center_size(r.left_center() + vec2(19., 0.), Vec2::splat(27.));
            center_text(ui, n, &format!("{:02}", i + 1), medium(12.), c.accent);
            ui.painter().galley(
                pos2(r.left() + 37., r.center().y - title.size().y / 2.),
                title,
                c.text,
            );
            if show_count {
                let cnt = v.notes.len();
                center_text(
                    ui,
                    Rect::from_center_size(r.right_center() - vec2(54., 0.), vec2(54., 30.)),
                    &format!("{cnt} note{}", if cnt == 1 { "" } else { "s" }),
                    font(12.),
                    c.muted,
                );
            }
            icon(
                ui,
                Rect::from_center_size(r.right_center() - vec2(14., 0.), Vec2::splat(24.)),
                if open[i] { "\u{e5cf}" } else { "\u{e5cc}" },
                18.,
                c.accent,
            );
            if open[i] {
                Frame::new()
                    .inner_margin(egui::Margin {
                        left: 29,
                        right: 4,
                        top: 3,
                        bottom: 7,
                    })
                    .show(ui, |ui| {
                        for (n, note) in v.notes.iter().enumerate() {
                            let dot = ui.cursor().min + vec2(-13., c.size * 0.61);
                            ui.painter().circle_filled(dot, 2.3, c.accent);
                            ui.push_id(n, |ui| chat::markdown::note(ui, c, note));
                        }
                    });
            }
        });
    }
    ui.data_mut(|d| d.insert_temp(id, open));
}

#[test]
fn only_count_actual_checkpoint_lines() {
    let data = notes("# OBJECTIVE:\n- One\n* Two\n**PENDING WORK**\nNone\nNEXT MOVE\nValidate");
    assert_eq!(data.len(), 2);
    assert_eq!(data[0].notes, ["One", "Two"]);
    assert_eq!(data[1].title, "Next actions");
    assert_eq!(reduction(0, 0), None);
    assert_eq!(format!("{:.2}", reduction(48291, 3842).unwrap()), "92.04");
}
