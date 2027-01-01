//! Native effort and access rows. Only the selected row needs an animation clock.
use super::*;

fn tone(c: Colors, index: usize) -> C {
    let colors = if c.dark {
        [0x6de6db, 0x78baff, 0xb79aff, 0xf99aca, 0xffc078]
    } else {
        [0x007972, 0x235ab6, 0x6640b4, 0xab306b, 0x974909]
    };
    hex(colors[index % colors.len()])
}

// One rounded strip mesh, with a moving highlight that spans both long edges.
// The row content is never covered or faded.
fn shine(ui: &Ui, r: Rect, c: Colors) {
    let phase = if c.motion && ui.is_enabled() && ui.input(|i| i.focused) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(67));
        ui.input(|i| (i.time / 4.6).fract() as f32)
    } else {
        0.34
    };
    let mut mesh = egui::Mesh::default();
    let rect = r.shrink(0.7);
    let radius = 13.;
    let mid = rect.shrink(radius);
    let mut points = Vec::with_capacity(86);
    for (i, origin) in [
        mid.left_top(),
        mid.right_top(),
        mid.right_bottom(),
        mid.left_bottom(),
    ]
    .into_iter()
    .enumerate()
    {
        for j in 0..=6 {
            let a = (2. + i as f32 + j as f32 / 6.) * std::f32::consts::FRAC_PI_2;
            let normal = Vec2::angled(a);
            points.push((origin + normal * radius, normal));
        }
        if i == 0 || i == 2 {
            for j in 1..30 {
                let t = j as f32 / 30.;
                points.push((
                    pos2(
                        if i == 0 {
                            mid.left() + mid.width() * t
                        } else {
                            mid.right() - mid.width() * t
                        },
                        if i == 0 { rect.top() } else { rect.bottom() },
                    ),
                    vec2(0., if i == 0 { -1. } else { 1. }),
                ));
            }
        }
    }
    let n = points.len() as u32;
    for (i, (point, normal)) in points.into_iter().enumerate() {
        let t = (point.x - r.left()) / r.width();
        let x = (t * 0.74 + phase).fract() * 5.;
        let band = mix(tone(c, x as usize), tone(c, x as usize + 1), x.fract());
        let glint = (1. - (t - (phase * 1.55 - 0.28)).abs() * 5.)
            .max(0.)
            .powi(2);
        let ink = mix(band, c.text, glint * 0.92);
        mesh.colored_vertex(
            point + normal * 0.6,
            ink.gamma_multiply(0.75 + 0.25 * glint),
        );
        mesh.colored_vertex(point - normal * 0.85, ink.gamma_multiply(0.76));
        mesh.colored_vertex(point - normal * 9., C::TRANSPARENT);
        let a = i as u32 * 3;
        let b = (i as u32 + 1) % n * 3;
        for k in [0, 1] {
            mesh.indices
                .extend([a + k, b + k, a + k + 1, a + k + 1, b + k, b + k + 1]);
        }
    }
    ui.painter().add(mesh);
}

pub(super) fn row(
    ui: &mut Ui,
    c: Colors,
    kind: &str,
    value: &str,
    active: bool,
    cursor: bool,
    profile: bool,
) -> Response {
    let effort = kind == "Effort";
    let (name, sub) = value.split_once(" · ").unwrap_or((value, ""));
    let (title, detail, rank, glyph): (&str, &str, usize, &str) =
        match name.to_ascii_lowercase().as_str() {
            "low" => ("Low", "Quick answers and focused checks", 1, ""),
            "medium" => ("Medium", "Balance speed and depth", 2, ""),
            "high" => ("High", "Plan ahead and check edge cases", 3, ""),
            "xhigh" => ("XHigh", "Compare approaches and test failures", 4, ""),
            "max" => ("Max", "Verify the whole task end to end", 5, ""),
            "default" => ("Default", "Use the model’s usual behavior", 0, "\u{e429}"),
            "ask" => ("Ask", "Confirm changes and commands first", 0, "\u{e897}"),
            "read only" => (
                "Read only",
                "Inspect files without making changes",
                1,
                "\u{e8f4}",
            ),
            "workspace" => (
                "Workspace write",
                "Edit project files, ask before sensitive changes",
                2,
                "\u{e2c8}",
            ),
            "full access" => (
                "Full access",
                "Skip tool approvals for this run",
                3,
                "\u{e002}",
            ),
            _ => (name, sub, 0, "\u{e429}"),
        };
    let detail = if effort && !profile && rank > 0 {
        "Native reasoning effort"
    } else {
        detail
    };
    let ink = if !effort && rank == 3 {
        c.error
    } else if rank == 0 && effort {
        tone(c, 1)
    } else {
        tone(c, if effort { rank.saturating_sub(1) } else { rank })
    };
    let width = ui.available_width();
    let lead = if width > 228. { 58. } else { 12. };
    let max = (width - lead - 38.).max(10.);
    let caption = ui.painter().layout(detail.into(), font(12.5), c.muted, max);
    let height = (caption.size().y + 39.).max(58.);
    let (r, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let response = button(
        ui,
        r,
        title,
        if active {
            mix(c.glass, ink, 0.105)
        } else {
            c.glass
        },
        if cursor && !active {
            c.accent
        } else {
            C::TRANSPARENT
        },
        14,
    );
    if ui.is_rect_visible(r) {
        if active && width > 80. {
            shine(ui, r, c);
        }
        if lead > 12. {
            let badge = Rect::from_center_size(r.left_center() + vec2(29., 0.), Vec2::splat(35.));
            ui.painter()
                .rect_filled(badge, 11, mix(c.surface, ink, 0.13));
            if glyph.is_empty() {
                for i in 0..5 {
                    let h = 6. + 3. * i as f32;
                    let base = badge.center() + vec2(-10. + 4.3 * i as f32, 9.);
                    ui.painter().rect_filled(
                        Rect::from_min_size(base - vec2(0., h), vec2(2.8, h)),
                        1,
                        if i < rank {
                            tone(c, i)
                        } else {
                            mix(c.surface, c.muted, 0.28)
                        },
                    );
                }
            } else {
                icon(ui, badge, glyph, 20., ink);
            }
        }
        line(
            ui,
            Rect::from_min_size(r.min + vec2(lead, 8.), vec2(max, 20.)),
            title,
            bold(15.),
            if !effort && rank == 3 {
                c.error
            } else {
                c.text
            },
        );
        ui.painter()
            .galley(r.min + vec2(lead, 30.), caption, c.muted);
        if active {
            let check = Rect::from_center_size(r.right_center() - vec2(21., 0.), Vec2::splat(22.));
            ui.painter().circle_filled(check.center(), 10., ink);
            icon(ui, check, "\u{e5ca}", 16., c.base);
        }
    }
    response
}
