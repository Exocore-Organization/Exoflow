use super::*;

// Reserve enough width for written answers. Egui columns justify the
// text, which can stretch short words to the length of a whole line.
fn fact_columns(width: f32, count: usize, compact: bool) -> usize {
    let minimum = if compact { 126. } else { 206. };
    let max = if compact { 4 } else { 3 };
    let cols = ((width + 8.) / (minimum + 8.)) as usize;
    let n = cols.clamp(1, max).min(count);
    if n > 2 && count % n == 1 && count.is_multiple_of(n - 1) {
        n - 1
    } else {
        n
    }
}

pub(super) fn stats(ui: &mut Ui, c: Colors, items: &[Fact]) {
    let available = ui.available_width();
    let size = c.size.clamp(14., 20.);
    let compact = items.iter().all(|f| {
        ui.painter()
            .layout_no_wrap(f.value.clone(), bold(size + 2.), c.text)
            .size()
            .x
            < 101.
            && !f.value.contains('\n')
    });
    let n = fact_columns(available, items.len(), compact);
    let spacing = 8.;
    let width = ((available - spacing * (n - 1) as f32) / n as f32).max(1.);
    let inset = if width < 115. { 6. } else { 12. };
    let max_width = (width - 2. * inset).max(1.);
    let ink = if compact { c.accent } else { c.text };
    let face = if compact {
        bold(size + 2.)
    } else {
        medium(size)
    };
    for (row_id, group) in items.chunks(n).enumerate() {
        let mut height = 0f32;
        let cells: Vec<_> = group
            .iter()
            .map(|f| {
                let label = ui.painter().layout(
                    f.label.clone(),
                    medium(12.5),
                    mix(c.muted, c.accent, 0.24),
                    max_width,
                );
                let value = ui
                    .painter()
                    .layout(f.value.clone(), face.clone(), ink, max_width);
                height = height.max(label.size().y + value.size().y + 27.);
                (label, value)
            })
            .collect();
        let (row, _) = ui.allocate_exact_size(vec2(available, height), Sense::hover());
        if !ui.is_rect_visible(row) {
            continue;
        }
        for (i, (label, value)) in cells.into_iter().enumerate() {
            let rect = Rect::from_min_size(
                row.min + vec2((width + spacing) * i as f32, 0.),
                vec2(width, height),
            );
            ui.painter().rect_filled(
                rect,
                12,
                mix(c.surface, c.accent, if c.dark { 0.085 } else { 0.065 }),
            );
            let mut inside = child(
                ui,
                rect.shrink2(vec2(inset, 10.)),
                &format!("fact-{row_id}-{i}"),
            );
            inside.spacing_mut().item_spacing.y = 5.;
            inside.add(egui::Label::new(label).selectable(true));
            inside.add(egui::Label::new(value).selectable(true));
        }
    }
}

fn scale(items: &[Datum], unit: &str) -> (f64, f64) {
    let low = items.iter().map(|d| d.value).fold(0., f64::min);
    let high = items
        .iter()
        .map(|d| d.value)
        .fold(if unit == "%" { 100. } else { 0. }, f64::max);
    (low, if low == high { 1. } else { high })
}

pub(super) fn bars(ui: &mut Ui, c: Colors, items: &[Datum], unit: &str) {
    let (lo, hi) = scale(items, unit);
    for d in items {
        let color = tint(&d.color, c);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&d.label).font(font(14.)).color(c.text));
            ui.label(
                RichText::new(format!("{}{unit}", d.value))
                    .font(medium(14.))
                    .color(color),
            );
        });
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 7.), Sense::hover());
        let x = |v| r.left() + r.width() * ((v - lo) / (hi - lo)) as f32;
        ui.painter().rect_filled(r, 4, c.glass);
        ui.painter().rect_filled(
            Rect::from_two_pos(pos2(x(0.), r.top()), pos2(x(d.value), r.bottom())),
            4,
            color,
        );
    }
}

pub(super) fn plot(ui: &mut Ui, c: Colors, items: &[Datum], unit: &str) {
    let (lo, hi) = scale(items, unit);
    let (outer, res) = ui.allocate_exact_size(
        vec2(ui.available_width().max(80.), 184.),
        Sense::click_and_drag(),
    );
    let painter = ui.painter_at(outer);
    let r = outer.shrink2(vec2(8., 12.));
    let r = Rect::from_min_max(r.min + vec2(52., 0.), r.max);
    let n = items.len() - 1;
    let id = ui.make_persistent_id("probe");
    let mut selected = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or(n).min(n);
    if let Some(p) = res.interact_pointer_pos().or(res.hover_pos()) {
        selected = (((p.x - r.left()) / r.width()).clamp(0., 1.) * n as f32).round() as usize;
        ui.data_mut(|d| d.insert_temp(id, selected));
    }
    let y = |v| r.bottom() - r.height() * ((v - lo) / (hi - lo)) as f32;
    for tick in 0..=4 {
        let v = lo + (hi - lo) * tick as f64 / 4.;
        let label = if v.abs() >= 10000. || v != 0. && v.abs() < 0.01 {
            format!("{v:.1e}")
        } else {
            format!("{:.2}", v)
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_owned()
        };
        painter.hline(r.x_range(), y(v), Stroke::new(1., c.border));
        line(
            ui,
            Rect::from_center_size(pos2(outer.left() + 27., y(v)), vec2(54., 20.)),
            &label,
            font(11.),
            c.muted,
        );
    }
    let points: Vec<_> = items
        .iter()
        .enumerate()
        .map(|(i, d)| {
            pos2(
                if n == 0 {
                    r.center().x
                } else {
                    r.left() + r.width() * i as f32 / n as f32
                },
                y(d.value),
            )
        })
        .collect();
    for pair in points.windows(2) {
        painter.line_segment([pair[0], pair[1]], Stroke::new(2., c.accent));
    }
    painter.vline(points[selected].x, r.y_range(), Stroke::new(1., c.muted));
    for (i, p) in points.iter().enumerate() {
        painter.circle_filled(
            *p,
            if i == selected { 5. } else { 2.8 },
            tint(&items[i].color, c),
        );
    }
    ui.horizontal_wrapped(|ui| {
        if chip(ui, c, "<", false) {
            selected = selected.saturating_sub(1);
        }
        if chip(ui, c, ">", false) {
            selected = (selected + 1).min(n);
        }
        let d = &items[selected];
        ui.label(
            RichText::new(format!("{}   {}{unit}", d.label, d.value))
                .font(medium(14.))
                .color(tint(&d.color, c)),
        );
    });
    ui.data_mut(|d| d.insert_temp(id, selected));
}

pub(super) fn table(ui: &mut Ui, c: Colors, columns: &[String], rows: &[Vec<String>]) {
    let narrow = ui.available_width() / (columns.len() as f32) < 110.;
    // Explicit left alignment for each cell also keeps the last line ragged.
    let cell = |ui: &mut Ui, title: &str, value: &str| {
        ui.scope_builder(
            UiBuilder::new().layout(Layout::top_down(Align::Min)),
            |ui| {
                if !title.is_empty() {
                    ui.add(
                        egui::Label::new(RichText::new(title).color(c.accent).font(medium(13.)))
                            .wrap(),
                    );
                }
                if !value.is_empty() {
                    ui.add(
                        egui::Label::new(formatted(value, None, c))
                            .wrap()
                            .selectable(true),
                    );
                }
            },
        );
    };
    if !narrow {
        ui.columns(columns.len(), |cols| {
            for (col, title) in cols.iter_mut().zip(columns) {
                cell(col, title, "");
            }
        });
    }
    for row in rows {
        ui.separator();
        if narrow {
            for (title, value) in columns.iter().zip(row) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(title).font(medium(13.)).color(c.muted));
                    ui.add(
                        egui::Label::new(formatted(value, None, c))
                            .wrap()
                            .selectable(true),
                    );
                });
            }
        } else {
            ui.columns(columns.len(), |cols| {
                for (col, value) in cols.iter_mut().zip(row) {
                    cell(col, "", value);
                }
            });
        }
    }
}

pub(super) fn flow(ui: &mut Ui, c: Colors, nodes: &[Node], edges: &[[usize; 2]]) {
    let mut levels = vec![0; nodes.len()];
    for i in 0..nodes.len() {
        for &[a, b] in edges {
            if a == i {
                levels[b] = levels[b].max(levels[a] + 1);
            }
        }
    }
    let mut counts = vec![0; levels.iter().max().unwrap() + 1];
    for &l in &levels {
        counts[l] += 1;
    }
    let id = ui.make_persistent_id("node");
    let mut active = ui
        .data(|d| d.get_temp::<usize>(id))
        .unwrap_or(0)
        .min(nodes.len() - 1);
    ScrollArea::horizontal().id_salt("flow").show(ui, |ui| {
        let width = ui
            .available_width()
            .max(*counts.iter().max().unwrap() as f32 * 110.);
        let (r, _) =
            ui.allocate_exact_size(vec2(width, counts.len() as f32 * 74. - 22.), Sense::hover());
        let mut ranks = vec![0; counts.len()];
        let slots: Vec<_> = levels
            .iter()
            .map(|&l| {
                let w = width / counts[l] as f32;
                let x = (ranks[l] as f32 + 0.5) * w;
                ranks[l] += 1;
                Rect::from_center_size(
                    r.min + vec2(x, 26. + l as f32 * 74.),
                    vec2((w - 10.).min(210.), 44.),
                )
            })
            .collect();
        for &[a, b] in edges {
            let p = slots[a].center_bottom();
            let q = slots[b].center_top();
            let stroke = Stroke::new(
                1.4,
                if active == a || active == b {
                    tint(&nodes[b].color, c)
                } else {
                    c.border
                },
            );
            let end = q - vec2(0., 9.);
            ui.painter().line_segment([p, end], stroke);
            ui.painter().arrow(end, q - end, stroke);
        }
        for (i, (slot, node)) in slots.into_iter().zip(nodes).enumerate() {
            let color = tint(&node.color, c);
            if ui
                .push_id(i, |ui| {
                    button(
                        ui,
                        slot,
                        &node.label,
                        mix(c.surface, color, if i == active { 0.19 } else { 0.07 }),
                        if i == active { color } else { c.border },
                        12,
                    )
                })
                .inner
                .clicked()
            {
                active = i;
            }
            line(ui, slot.shrink(8.), &node.label, medium(13.), color);
        }
    });
    ui.data_mut(|d| d.insert_temp(id, active));
    let node = &nodes[active];
    ui.label(
        RichText::new(&node.label)
            .font(bold(15.))
            .color(tint(&node.color, c)),
    );
    if !node.detail.is_empty() {
        ui.add(egui::Label::new(&node.detail).wrap());
    }
}

pub(super) fn drawing(ui: &mut Ui, c: Colors, paths: &[Path], labels: &[Caption]) {
    let w = ui.available_width().max(20.);
    let (r, _) = ui.allocate_exact_size(vec2(w, (w * 0.6).clamp(155., 320.)), Sense::hover());
    let painter = ui.painter_at(r);
    let area = r.shrink(7.);
    let p = |x, y| area.min + area.size() * vec2(x, y) / 100.;
    for path in paths {
        painter.add(egui::Shape::line(
            path.points.iter().map(|&[x, y]| p(x, y)).collect(),
            Stroke::new(2.2, tint(&path.color, c)),
        ));
    }
    for label in labels {
        let galley = painter.layout(label.text.clone(), medium(13.), c.text, r.width().min(144.));
        let start = p(label.x, label.y) - galley.size() * 0.5;
        painter.galley(start.min(r.max - galley.size()).max(r.min), galley, c.text);
    }
}
