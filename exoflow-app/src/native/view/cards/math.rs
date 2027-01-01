//! Interactive mathematical figures. Only explicit numeric parameters are
//! accepted. Mathematical notation is typeset locally and never evaluated.
use super::*;
mod notation;

#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Math {
    Quadratic {
        a: f32,
        b: f32,
        c: f32,
    },
    Triangle {
        a: f32,
        b: f32,
    },
    #[serde(rename = "math")]
    Formula {
        latex: String,
    },
}

#[derive(Clone, Copy)]
struct Parameters {
    values: [f32; 3],
    range: f32,
    probe: f32,
}

impl Math {
    pub(super) fn valid(&self) -> bool {
        match self {
            Self::Formula { latex } => !latex.trim().is_empty() && latex.len() <= 1024,
            Self::Triangle { a, b } => [*a, *b].iter().all(|v| *v > 0. && *v <= 1000.),
            Self::Quadratic { a, b, c } => [*a, *b, *c].iter().all(|v| v.abs() <= 100.),
        }
    }
    pub(super) fn render(&self, ui: &mut Ui, c: Colors) {
        let (name, values) = match self {
            Self::Formula { latex } => return equation(ui, c, latex),
            Self::Triangle { a, b } => ("Right triangle", [*a, *b, 0.]),
            Self::Quadratic { a, b, c } => ("Quadratic", [*a, *b, *c]),
        };
        let initial = Parameters {
            values,
            range: 4.,
            probe: 0.,
        };
        let id = ui.make_persistent_id((name, values.map(f32::to_bits)));
        let mut params = ui.data(|d| d.get_temp::<Parameters>(id)).unwrap_or(initial);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(name).font(medium(15.)).color(c.text));
            if ui.button("Reset").clicked() {
                params = initial;
            }
        });
        let triangle = matches!(self, Self::Triangle { .. });
        let wide = ui.available_width() >= 570.;
        let controls = |ui: &mut Ui, p: &mut Parameters| {
            let [a, b, k] = &mut p.values;
            if triangle {
                let span = (values[0].max(values[1]) * 2.).clamp(10., 1000.);
                slider(ui, "Height a", a, values[0].min(0.1)..=span, c);
                slider(ui, "Base b", b, values[1].min(0.1)..=span, c);
                ui.label(
                    RichText::new(format!("c = √(a² + b²) = {:.3}", a.hypot(*b))).color(c.accent),
                );
            } else {
                let span = values
                    .iter()
                    .fold(5.0_f32, |x, v| x.max(v.abs() * 2.))
                    .min(100.);
                slider(ui, "a", a, -span..=span, c);
                slider(ui, "b", b, -span..=span, c);
                slider(ui, "c", k, -span..=span, c);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(p.range > 0.25, egui::Button::new("Zoom +"))
                        .clicked()
                    {
                        p.range *= 0.5;
                    }
                    if ui
                        .add_enabled(p.range < 64., egui::Button::new("Zoom −"))
                        .clicked()
                    {
                        p.range *= 2.;
                    }
                });
            }
        };
        let figure = |ui: &mut Ui, p: &mut Parameters| {
            if triangle {
                right_triangle(ui, c, p.values[0], p.values[1]);
            } else {
                plot(ui, c, p);
            }
        };
        if wide {
            ui.columns(2, |cols| {
                controls(&mut cols[0], &mut params);
                figure(&mut cols[1], &mut params);
            });
        } else {
            figure(ui, &mut params);
            controls(ui, &mut params);
        }
        ui.data_mut(|d| d.insert_temp(id, params));
    }
}

fn slider(ui: &mut Ui, label: &str, v: &mut f32, limits: std::ops::RangeInclusive<f32>, c: Colors) {
    ui.horizontal_wrapped(|ui| {
        let width = ui.available_width();
        ui.label(RichText::new(label).color(c.muted));
        ui.spacing_mut().slider_width = (width - 151.).max(48.);
        ui.add(egui::Slider::new(v, limits).max_decimals(3))
            .widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), f64::from(*v), label));
    });
}

fn right_triangle(ui: &mut Ui, c: Colors, a: f32, b: f32) {
    let width = ui.available_width().max(1.);
    let (r, _) = ui.allocate_exact_size(
        vec2(width, (width * 0.58).clamp(155., 245.)),
        Sense::hover(),
    );
    let p = ui.painter().with_clip_rect(r);
    let scale = ((r.width() - 50.).max(1.) / b)
        .min((r.height() - 48.) / a)
        .min(1e20);
    let legs = vec2(b, a) * scale;
    let origin = r.center() + vec2(-legs.x * 0.5 + 6., legs.y * 0.5);
    let side = origin - vec2(0., legs.y);
    let foot = origin + vec2(legs.x, 0.);
    p.add(egui::Shape::convex_polygon(
        vec![origin, side, foot],
        c.accent.gamma_multiply(0.12),
        Stroke::new(2., c.accent),
    ));
    let d = legs.min_elem().min(30.) / 3.;
    p.add(egui::Shape::line(
        vec![
            origin + vec2(0., -d),
            origin + vec2(d, -d),
            origin + vec2(d, 0.),
        ],
        Stroke::new(1., c.muted),
    ));
    p.text(
        origin.lerp(side, 0.5) - vec2(9., 0.),
        Align2::RIGHT_CENTER,
        "a",
        medium(16.),
        c.text,
    );
    p.text(
        origin.lerp(foot, 0.5) + vec2(0., 6.),
        Align2::CENTER_TOP,
        "b",
        medium(16.),
        c.text,
    );
    p.text(
        side.lerp(foot, 0.5) + vec2(9., -5.),
        Align2::LEFT_BOTTOM,
        "c",
        medium(16.),
        c.accent,
    );
}

fn evaluate([a, b, c]: [f32; 3], x: f32) -> f32 {
    (a * x + b) * x + c
}

fn y_bounds(coeff: [f32; 3], range: f32) -> (f32, f32) {
    let [a, b, _] = coeff;
    let vertex = if a == 0. {
        0.
    } else {
        (-b / (2. * a)).clamp(-range, range)
    };
    let y = [-range, vertex, range].map(|x| evaluate(coeff, x));
    let lo = y.iter().copied().fold(f32::INFINITY, f32::min);
    let hi = y.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let margin = ((hi - lo) * 0.1).max(0.2);
    (lo - margin, hi + margin)
}

fn polynomial(coefficients: [f32; 3]) -> String {
    let mut out = String::new();
    for (v, power) in coefficients.into_iter().zip(["x²", "x", ""]) {
        if v == 0. {
            continue;
        }
        if out.is_empty() {
            if v < 0. {
                out.push('−');
            }
        } else {
            out.push_str(if v < 0. { " − " } else { " + " });
        }
        if v.abs() != 1. || power.is_empty() {
            out.push_str(&v.abs().to_string());
        }
        out.push_str(power);
    }
    if out.is_empty() {
        out.push('0');
    }
    out
}

fn plot(ui: &mut Ui, c: Colors, p: &mut Parameters) {
    ui.label(RichText::new(format!("y = {}", polynomial(p.values))).color(c.accent));
    let width = ui.available_width().max(1.);
    let (r, response) = ui.allocate_exact_size(
        vec2(width, (width * 0.6).clamp(165., 240.)),
        Sense::click_and_drag(),
    );
    let g = r.shrink2(vec2((width * 0.1).min(20.), 18.));
    let painter = ui.painter().with_clip_rect(r);
    painter.rect_filled(r, 10, c.base);
    let range = p.range;
    let (lo, hi) = y_bounds(p.values, range);
    let x_at = |x: f32| g.center().x + x / range * g.width() * 0.5;
    let y_at = |y: f32| g.bottom() - (y - lo) / (hi - lo) * g.height();
    let point = |x: f32| pos2(x_at(x), y_at(evaluate(p.values, x)));
    let grid = Stroke::new(1., mix(c.base, c.muted, 0.21));
    for i in 0..=8 {
        let f = i as f32 / 8.;
        painter.vline(g.left() + g.width() * f, g.y_range(), grid);
        painter.hline(g.x_range(), g.top() + g.height() * f, grid);
    }
    let axis = Stroke::new(1., c.muted);
    painter.vline(g.center().x, g.y_range(), axis);
    if (lo..=hi).contains(&0.) {
        painter.hline(g.x_range(), y_at(0.), axis);
    }
    for x in [-range, range] {
        painter.text(
            pos2(x_at(x), r.bottom()),
            Align2::CENTER_BOTTOM,
            x.to_string(),
            font(12.),
            c.muted,
        );
    }
    for (y, pos) in [(hi, r.top()), (lo, g.bottom())] {
        painter.text(
            pos2(g.center().x, pos),
            Align2::CENTER_TOP,
            format!("{y:.1}"),
            font(12.),
            c.muted,
        );
    }
    painter.add(egui::Shape::line(
        (0..=128)
            .map(|i| point((i as f32 / 64. - 1.) * range))
            .collect(),
        Stroke::new(2., c.accent),
    ));
    if let Some(at) = response
        .interact_pointer_pos()
        .or_else(|| response.hover_pos())
    {
        p.probe = ((at.x - g.center().x) * 2. / g.width()).clamp(-1., 1.);
    }
    let x = p.probe * range;
    let y = evaluate(p.values, x);
    let probe = point(x);
    painter.line_segment(
        [probe, pos2(probe.x, g.bottom())],
        Stroke::new(1., c.accent),
    );
    painter.circle(probe, 4., c.base, Stroke::new(2., c.accent));
    ui.label(RichText::new(format!("x = {x:.2}    y = {y:.3}")).color(c.text));
}

pub(in crate::native::view) fn equation(ui: &mut Ui, c: Colors, latex: &str) {
    if !notation::render(ui, c, latex) {
        ui.add(
            egui::Label::new(RichText::new(latex).monospace())
                .wrap()
                .selectable(true),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn polynomial_hides_zero_terms() {
        assert_eq!(polynomial([1., 0., -2.]), "x² − 2");
        assert_eq!(polynomial([-1., 1., 1.]), "−x² + x + 1");
        assert_eq!(polynomial([0.; 3]), "0");
    }

    #[test]
    fn plot_bounds_include_turning_points_and_flat_lines() {
        for p in [
            [1., 1., 1.],
            [-3., 5., -5.],
            [0., 0., 3.],
            [0., 8., -4.],
            [1., 100., 0.],
        ] {
            let (lo, hi) = y_bounds(p, 4.);
            for i in -400..=400 {
                assert!((lo..hi).contains(&evaluate(p, i as f32 / 100.)));
            }
        }
    }
    #[test]
    fn mathematical_inputs_are_data_only() {
        for data in [
            json!({"type":"triangle","a":3,"b":4}),
            json!({"type":"math","latex":r"\frac{1}{2}"}),
            json!({"type":"quadratic","a":-1,"b":3,"c":0}),
        ] {
            assert!(serde_json::from_value::<Math>(data).unwrap().valid());
        }
        assert!(!Math::Triangle { a: 0., b: 1. }.valid());
        assert!(
            !Math::Quadratic {
                a: f32::NAN,
                b: 0.,
                c: 0.
            }
            .valid()
        );
        assert!(
            serde_json::from_value::<Math>(json!({"type":"math","latex":"x","eval":"exec"}))
                .is_err()
        );
    }
}
