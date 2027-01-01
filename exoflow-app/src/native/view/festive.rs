//! Staggered fireworks animate only while the welcome scene is visible and active.
use super::*;
use chrono::{Datelike, NaiveDate};
use std::{f32::consts::TAU, time::Duration};

pub(super) fn year(modern: bool, today: NaiveDate) -> Option<i32> {
    if modern {
        Some(2027)
    } else if today.ordinal() == 1 {
        Some(today.year())
    } else {
        None
    }
}

pub(super) fn sky(ui: &Ui, r: Rect, c: Colors) {
    let mut mesh = egui::Mesh::default();
    let glow = mix(
        c.base,
        if c.dark { hex(0x535884) } else { hex(0xffce73) },
        0.29,
    );
    for (point, ink) in [
        (r.left_top(), c.base),
        (r.center_top(), glow),
        (r.right_top(), c.base),
        (r.left_center(), c.base),
        (r.center(), c.base),
        (r.right_center(), c.base),
    ] {
        mesh.colored_vertex(point, ink);
    }
    mesh.indices.extend([0, 1, 3, 1, 3, 4, 1, 2, 4, 2, 4, 5]);
    ui.painter().add(mesh);
}

fn spark(p: &egui::Painter, at: egui::Pos2, size: f32, color: C) {
    for (w, h) in [(size, size * 0.23), (size * 0.23, size * 1.2)] {
        p.add(egui::Shape::convex_polygon(
            vec![
                at - vec2(0., h),
                at + vec2(w, 0.),
                at + vec2(0., h),
                at - vec2(w, 0.),
            ],
            color,
            Stroke::NONE,
        ));
    }
}

pub(super) fn preview(p: &egui::Painter, at: egui::Pos2, color: C) {
    for i in 0..12 {
        let ray = Vec2::angled(i as f32 * TAU / 12.);
        p.line_segment(
            [at + ray * 4., at + ray * if i % 2 == 0 { 13. } else { 9. }],
            Stroke::new(1.5, color),
        );
    }
    spark(p, at + vec2(20., -6.), 4., color);
    spark(p, at + vec2(29., 6.), 3., color);
}

/// Staggered arcs with ballistic falloff and a thinner second ring.
fn burst(p: &egui::Painter, at: egui::Pos2, radius: f32, ink: C, time: f32) {
    let phase = (time / 1.15).clamp(0., 1.);
    let ink = ink.gamma_multiply(((2.6 - time) / 1.35).clamp(0., 1.));
    let radius = radius * (1. - 0.95 * (1. - phase).powi(3));
    if radius < 2. {
        return;
    }
    let count = if radius < 28. { 14 } else { 26 };
    let gravity = vec2(0., radius * 0.26 * phase);
    for i in 0..count {
        let angle = (i as f32 + 0.23) * TAU / count as f32;
        let ray = Vec2::angled(angle) * radius * (1. - ((i * 7) % 5) as f32 * 0.054);
        let trail = |t: f32| at + ray * t + gravity * t * t;
        for (from, to, alpha) in [(0.13, 0.48, 0.32), (0.48, 0.77, 0.68), (0.77, 0.89, 0.9)] {
            p.line_segment(
                [trail(from), trail(to)],
                Stroke::new(1.2, ink.gamma_multiply(alpha)),
            );
        }
        p.circle_filled(trail(1.), if i % 4 == 0 { 1.65 } else { 1.05 }, ink);
        if i % 7 == 0 && radius > 32. {
            spark(p, trail(1.15), 3., ink);
        }
    }
    spark(p, at, 4., ink);
}

// Outward-facing striped party horn, with a brass lip and streamers.
fn horn(p: &egui::Painter, start: egui::Pos2, side: f32, length: f32, gold: C, stripe: C) {
    let axis = vec2(side * 0.82, -0.57);
    let across = vec2(side * 0.57, 0.82);
    let point = |t: f32, h: f32| start + (axis * t + across * h) * length;
    for i in 0..5 {
        let a = i as f32 / 5.;
        let b = a + 0.2;
        let width = |t: f32| 0.06 + t * t * 0.21;
        p.add(egui::Shape::convex_polygon(
            vec![
                point(a, -width(a)),
                point(b, -width(b)),
                point(b, width(b)),
                point(a, width(a)),
            ],
            if i % 2 == 0 { gold } else { stripe },
            Stroke::NONE,
        ));
    }
    p.line_segment([point(1., -0.28), point(1., 0.28)], Stroke::new(2., gold));
    for i in [-1., 0., 1.] {
        let path = (0..9)
            .map(|j| {
                let t = j as f32 / 8.;
                point(
                    1.11 + 0.47 * t,
                    i * (0.12 + 0.26 * t) + (t * TAU).sin() * 0.06 + 0.08 * t * t,
                )
            })
            .collect();
        p.add(egui::Shape::line(
            path,
            Stroke::new(1.5, if i == 0. { stripe } else { gold }),
        ));
    }
}

pub(super) fn celebrate(ui: &Ui, r: Rect, c: Colors) {
    if !ui.is_rect_visible(r) {
        return;
    }
    let p = ui.painter();
    let now = ui.input(|i| i.time);
    let motion = c.motion && ui.is_enabled() && ui.input(|i| i.focused);
    let elapsed = if motion {
        let id = ui.make_persistent_id(("celebration", c.modern));
        let replay = ui.input(|i| {
            i.pointer.primary_clicked()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|point| r.contains(point))
        });
        let start = ui.data_mut(|data| {
            let first = data.get_temp_mut_or_insert_with(id, || now);
            if replay {
                *first = now;
            }
            *first
        });
        (now - start).max(0.) as f32
    } else {
        2.
    };
    if motion {
        ui.ctx().request_repaint_after(Duration::from_millis(80));
    }
    let phase = |delay: f32| {
        if motion {
            (elapsed - delay).rem_euclid(2.8)
        } else {
            1.15
        }
    };

    let center = r.center();
    let half = (ui.available_width() * 0.5).min(290.);
    let scale = (r.height() / 104.).min(half / 166.);
    let gold = if c.dark { hex(0xffd482) } else { hex(0xb16911) };
    let ice = if c.dark { hex(0x9dbdff) } else { hex(0x3861b4) };
    let rose = if c.dark { hex(0xff9fa0) } else { hex(0xb44354) };
    let tones = if c.modern {
        [gold, ice, rose]
    } else {
        [gold, c.text, mix(gold, c.text, 0.46)]
    };

    for (side, tone, delay) in [(-1., tones[0], 0.), (1., tones[1], 1.17)] {
        let x = half * 0.66;
        let radius = (half * 0.245).min(r.height() * 0.62);
        let y = if side < 0. { -0.26 } else { -0.13 };
        burst(
            p,
            center + vec2(side * x, y * r.height()),
            radius,
            tone,
            phase(delay),
        );
        if half > 210. {
            burst(
                p,
                center + vec2(side * half * 0.9, 0.28 * r.height()),
                radius * 0.39,
                tones[2],
                phase(delay + 0.74),
            );
        }
        horn(
            p,
            center + vec2(side * r.width() * 0.55, 0.48 * r.height()),
            side,
            28. * scale,
            gold,
            tones[2],
        );
    }
    for i in 0..32 {
        let side = if i % 2 == 0 { -1. } else { 1. };
        let x = (i * 13 % 31) as f32 / 31.;
        let y = (i * 17 % 37) as f32 / 37.;
        let fall = if motion {
            (elapsed * 1.9 + i as f32).sin() * 0.055
        } else {
            0.
        };
        let point = center
            + vec2(
                side * (0.19 + 0.77 * x) * half,
                (y * 1.32 - 0.78 - fall) * r.height(),
            );
        if r.expand(5.).contains(point) && c.pet {
            continue;
        }
        let ink = tones[i % 3].gamma_multiply(0.84);
        if i % 4 == 0 {
            spark(p, point, 4. * scale, ink);
        } else {
            let v = Vec2::angled(i as f32 * 2.3 + fall * 4.) * scale * 2.4;
            p.line_segment([point - v, point + v], Stroke::new(scale * 2., ink));
        }
    }
    if !c.pet {
        burst(
            p,
            center - vec2(0., r.height() * 0.1),
            r.height() * 0.36,
            tones[2],
            phase(0.42),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn original_observes_local_new_year_and_2027_can_be_kept() {
        let jan = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        assert_eq!(year(false, jan), Some(2027));
        assert_eq!(year(false, jan.succ_opt().unwrap()), None);
        assert_eq!(year(true, jan.succ_opt().unwrap()), Some(2027));
    }
}
