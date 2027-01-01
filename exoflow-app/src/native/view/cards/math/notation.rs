//! A bounded TeX subset. Each fragment is aligned to y=0, with the
//! height above and below that axis tracked separately for nested layouts.
use super::*;
use egui::Shape;

#[derive(Default)]
struct Fragment {
    width: f32,
    above: f32,
    below: f32,
    parts: Vec<Shape>,
}
impl Fragment {
    fn place(&mut self, mut item: Self, x: f32, y: f32) {
        self.above = self.above.max(item.above - y);
        self.below = self.below.max(item.below + y);
        self.width = self.width.max(x + item.width);
        for part in &mut item.parts {
            part.translate(vec2(x, y));
        }
        self.parts.extend(item.parts);
    }
    fn line(&mut self, from: (f32, f32), to: (f32, f32), color: C) {
        self.parts.push(Shape::line_segment(
            [pos2(from.0, from.1), pos2(to.0, to.1)],
            Stroke::new(1.3, color),
        ));
    }
    fn fraction(n: Self, d: Self, col: C) -> Self {
        let width = n.width.max(d.width) + 8.;
        let mut f = Self {
            width,
            ..Default::default()
        };
        let left = (width - n.width) * 0.5;
        let top = -n.below - 2.;
        f.place(n, left, top);
        let left = (width - d.width) * 0.5;
        let bottom = d.above + 2.;
        f.place(d, left, bottom);
        f.line((1., 0.), (width - 1., 0.), col);
        f
    }
    fn decorate(self, op: &str, col: C) -> Self {
        let mut f = Self::default();
        f.place(self, 4., 0.);
        f.width += 4.;
        f.above += 3.;
        f.below += 3.;
        let (w, t, b) = (f.width, -f.above, f.below);
        match op {
            "boxed" | "bbox" => f.parts.push(Shape::rect_stroke(
                Rect::from_min_max(pos2(0., t), pos2(w, b)),
                2,
                Stroke::new(1.3, col),
                egui::StrokeKind::Inside,
            )),
            "overbrace" | "underbrace" => {
                let side = if op == "overbrace" { -1. } else { 1. };
                let y = if side < 0. {
                    f.above += 6.;
                    t
                } else {
                    f.below += 6.;
                    b
                };
                let k = w * 0.5;
                let curve = [
                    (0., 0.),
                    (3., 3.),
                    (k - 3., 3.),
                    (k, 6.),
                    (k + 3., 3.),
                    (w - 3., 3.),
                    (w, 0.),
                ];
                f.parts.push(Shape::line(
                    curve
                        .into_iter()
                        .map(|(x, offset)| pos2(x, y + offset * side))
                        .collect(),
                    Stroke::new(1.2, col),
                ));
            }
            "overline" => f.line((0., t), (w, t), col),
            "underline" => f.line((0., b), (w, b), col),
            _ => {
                if op != "bcancel" {
                    f.line((0., b), (w, t), col);
                }
                if op != "cancel" {
                    f.line((0., t), (w, b), col);
                }
            }
        }
        f
    }
}

struct Parser<'a> {
    rest: &'a str,
    painter: &'a egui::Painter,
    fuel: usize,
}

impl Parser<'_> {
    fn token(&self, s: &str, size: f32, col: C) -> Fragment {
        let text = self.painter.layout_no_wrap(s.into(), font(size), col);
        if s.trim().is_empty() {
            return Fragment {
                width: text.size().x,
                ..Default::default()
            };
        }
        let half = text.size().y * 0.5;
        Fragment {
            width: text.size().x,
            above: half,
            below: half,
            parts: vec![Shape::galley(pos2(0., -half), text, col)],
        }
    }
    fn literal(&mut self) -> Option<&str> {
        let (text, rest) = self.rest.strip_prefix('{')?.split_once('}')?;
        self.rest = rest;
        Some(text)
    }
    fn next_char(&mut self) -> Option<char> {
        let ch = self.rest.chars().next()?;
        self.rest = &self.rest[ch.len_utf8()..];
        Some(ch)
    }
    fn row(&mut self, size: f32, col: C, depth: usize) -> Option<Fragment> {
        let mut row = Fragment::default();
        let mut style = col;
        loop {
            self.rest = self.rest.trim_start();
            if self.rest.is_empty()
                || self.rest.starts_with(['}', '&'])
                || self.rest.starts_with(r"\\")
                || self.rest.starts_with(r"\end{")
            {
                break;
            }
            if let Some(tail) = self.rest.strip_prefix(r"\color{") {
                let (value, rest) = tail.split_once('}')?;
                style = ink(value)?;
                self.rest = rest;
                continue;
            }
            let stacked = self.rest.starts_with(r"\underbrace")
                || self.rest.starts_with(r"\overbrace")
                || self.rest.starts_with(r"\sum")
                || self.rest.starts_with(r"\lim");
            let body = self.atom(size, style, depth)?;
            let mut base = Fragment::default();
            let mut scripts = Vec::new();
            let mut width = body.width;
            let (above, below) = (body.above, body.below);
            for _ in 0..2 {
                self.rest = self.rest.trim_start();
                if !self.rest.starts_with(['_', '^']) {
                    break;
                }
                let sup = self.next_char()? == '^';
                let piece = self.atom((size * 0.73).max(11.), style, depth + 1)?;
                if stacked {
                    width = width.max(piece.width);
                }
                scripts.push((piece, sup));
            }
            let x = (width - body.width) * 0.5;
            base.place(body, x, 0.);
            for (piece, sup) in scripts {
                let x = if stacked {
                    (width - piece.width) * 0.5
                } else {
                    width
                };
                let y = if stacked {
                    if sup {
                        -above - piece.below
                    } else {
                        below + piece.above
                    }
                } else if sup {
                    -above * 0.86
                } else {
                    below * 0.86
                };
                base.place(piece, x, y);
            }
            row.place(base, row.width, 0.);
        }
        Some(row)
    }

    fn atom(&mut self, size: f32, col: C, depth: usize) -> Option<Fragment> {
        if depth > 12 {
            return None;
        }
        self.fuel = self.fuel.checked_sub(1)?;
        self.rest = self.rest.trim_start();
        let ch = self.next_char()?;
        if ch == '{' {
            let row = self.row(size, col, depth + 1)?;
            self.rest = self.rest.strip_prefix('}')?;
            return Some(row);
        }
        if ch != '\\' {
            if matches!(ch, '}' | '_' | '^' | '&') {
                return None;
            }
            let mut bytes = [0; 4];
            return Some(self.token(
                match ch {
                    '+' => " + ",
                    '-' => " − ",
                    '=' => " = ",
                    '<' => " < ",
                    '>' => " > ",
                    ',' => ", ",
                    _ => ch.encode_utf8(&mut bytes),
                },
                size,
                col,
            ));
        }
        let len = self
            .rest
            .bytes()
            .take_while(u8::is_ascii_alphabetic)
            .count();
        let (command, rest) = self.rest.split_at(len);
        self.rest = rest;
        Some(match command {
            "" => {
                let ch = self.next_char()?;
                if !matches!(ch, ',' | ';' | ' ' | ':' | '!' | '%' | '_' | '{' | '}') {
                    return None;
                }
                let mut buf = [0; 4];
                self.token(
                    if matches!(ch, ',' | ';' | ' ' | ':' | '!') {
                        " "
                    } else {
                        ch.encode_utf8(&mut buf)
                    },
                    size,
                    col,
                )
            }
            "frac" | "tfrac" | "dfrac" => {
                let size = (size * 0.91).max(12.);
                let n = self.atom(size, col, depth + 1)?;
                let d = self.atom(size, col, depth + 1)?;
                Fragment::fraction(n, d, col)
            }
            "cancel" | "bcancel" | "xcancel" | "boxed" | "bbox" | "underbrace" | "overbrace"
            | "overline" | "underline" => self.atom(size, col, depth + 1)?.decorate(command, col),
            "sqrt" => {
                if self.rest.starts_with('[') {
                    return None;
                }
                let item = self.atom(size, col, depth + 1)?;
                let (top, bottom) = (-item.above - 1., item.below - 1.);
                let mut root = Fragment::default();
                root.place(item, 15., 0.);
                root.above += 2.;
                root.parts.push(Shape::line(
                    vec![
                        pos2(0., 1.),
                        pos2(3., -1.),
                        pos2(7., bottom),
                        pos2(12., top),
                        pos2(root.width, top),
                    ],
                    Stroke::new(1.4, col),
                ));
                root
            }
            "textcolor" => {
                let tint = ink(self.literal()?)?;
                self.atom(size, tint, depth + 1)?
            }
            "text" | "mathrm" | "operatorname" => {
                let literal = self.literal()?.to_owned();
                self.token(&literal, size, col)
            }
            "int" => self.token("∫", size * 1.65, col),
            "sum" => self.token("∑", size * 1.45, col),
            "begin" => {
                let env = self.literal()?.to_owned();
                self.matrix(&env, size, col, depth + 1)?
            }
            "left" | "right" | "displaystyle" | "limits" => Fragment::default(),
            _ => self.token(
                match command {
                    "sin" | "cos" | "tan" | "log" | "ln" | "lim" | "max" | "min" => command,
                    "quad" | "qquad" => "   ",
                    "times" => " × ",
                    "cdot" => " · ",
                    "div" => " ÷ ",
                    "pm" => " ± ",
                    "alpha" => "α",
                    "beta" => "β",
                    "gamma" => "γ",
                    "delta" => "δ",
                    "pi" => "π",
                    "theta" => "θ",
                    "lambda" => "λ",
                    "sigma" => "σ",
                    "mu" => "μ",
                    "Delta" => "Δ",
                    "phi" => "φ",
                    "omega" => "ω",
                    "infty" => "∞",
                    "rightarrow" | "to" => " → ",
                    "approx" => " ≈ ",
                    "ne" | "neq" => " ≠ ",
                    "le" | "leq" => " ≤ ",
                    "ge" | "geq" => " ≥ ",
                    "partial" => "∂",
                    "dots" | "ldots" => "…",
                    "cdots" => "⋯",
                    _ => return None,
                },
                size,
                col,
            ),
        })
    }

    fn matrix(&mut self, env: &str, size: f32, col: C, depth: usize) -> Option<Fragment> {
        if !matches!(env, "matrix" | "bmatrix" | "pmatrix" | "aligned") {
            return None;
        }
        let mut rows = Vec::new();
        let mut widths = [0_f32; 8];
        let mut total = 0.;
        loop {
            if rows.len() >= 10 {
                return None;
            }
            let mut cells = Vec::new();
            let mut above = 0_f32;
            let mut below = 0_f32;
            loop {
                let width = widths.get_mut(cells.len())?;
                let cell = self.row((size * 0.9).max(12.), col, depth)?;
                above = above.max(cell.above);
                below = below.max(cell.below);
                *width = width.max(cell.width);
                cells.push(cell);
                if !self.rest.starts_with('&') {
                    break;
                }
                self.next_char()?;
            }
            total += above + below + 4.;
            rows.push((cells, above, below));
            if !self.rest.starts_with(r"\\") {
                break;
            }
            self.rest = &self.rest[2..];
        }
        self.rest = self.rest.strip_prefix(r"\end")?;
        if self.literal()? != env {
            return None;
        }
        let mut f = Fragment::default();
        let mut y = -total * 0.5;
        for (cells, above, below) in rows {
            let mut x = 9.;
            y += above + 2.;
            for (i, cell) in cells.into_iter().enumerate() {
                let pad = widths[i] - cell.width;
                let dx = if env == "aligned" {
                    if i % 2 == 0 { pad } else { 0. }
                } else {
                    pad * 0.5
                };
                f.place(cell, x + dx, y);
                x += widths[i] + if env == "aligned" { 1. } else { 12. };
            }
            y += below + 2.;
        }
        f.width += 9.;
        let half = total * 0.5;
        if matches!(env, "bmatrix" | "pmatrix") {
            f.above = half;
            f.below = half;
            for (x, delta) in [(1., 5.), (f.width - 1., -5.)] {
                let d = if env == "pmatrix" { half * 0.45 } else { 0. };
                f.parts.push(Shape::line(
                    vec![
                        pos2(x + delta, -half),
                        pos2(x, -half + d),
                        pos2(x, half - d),
                        pos2(x + delta, half),
                    ],
                    Stroke::new(1.3, col),
                ));
            }
        }
        Some(f)
    }
}

fn ink(value: &str) -> Option<C> {
    let rgb = match value {
        "red" => 0xeb5a5a,
        "blue" => 0x448dea,
        "green" => 0x1bad6e,
        "orange" => 0xef8a2b,
        "purple" => 0x9460ee,
        "yellow" => 0xd9ad35,
        "pink" => 0xeb77ad,
        "cyan" => 0x17a3c1,
        "white" => 0xffffff,
        "black" => 0,
        value if value.len() == 7 => u32::from_str_radix(value.strip_prefix('#')?, 16).ok()?,
        _ => return None,
    };
    Some(hex(rgb))
}

fn parse(painter: &egui::Painter, c: Colors, s: &str) -> Option<Fragment> {
    if s.len() > 1024 {
        return None;
    }
    let mut parser = Parser {
        rest: s.trim(),
        painter,
        fuel: 256,
    };
    let row = parser.row(c.size.clamp(17., 24.), c.text, 0)?;
    (parser.rest.is_empty() && row.width > 0. && row.above + row.below < 480.).then_some(row)
}

pub(super) fn render(ui: &mut Ui, c: Colors, s: &str) -> bool {
    let Some(row) = parse(ui.painter(), c, s) else {
        return false;
    };
    let draw = |ui: &mut Ui| {
        let w = ui.available_width().max(row.width + 6.);
        let (r, _) = ui.allocate_exact_size(vec2(w, row.above + row.below + 12.), Sense::hover());
        let offset = vec2(r.center().x - row.width * 0.5, r.top() + 6. + row.above);
        for mut part in row.parts {
            part.translate(offset);
            ui.painter().add(part);
        }
    };
    if row.width + 6. > ui.available_width() {
        ScrollArea::horizontal()
            .auto_shrink([false, true])
            .show(ui, draw);
    } else {
        draw(ui);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layout_and_input_limits() {
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let colors = Colors::load(ui, &Value::Null);
            for expression in [
                r"\frac{a+b}{c+d}",
                r"\frac{\cancel{5} \times 3}{\bcancel{5} \times 2}=\frac32",
                r"\int_0^1 x^2\,dx=\frac13",
                r"\boxed{\frac{d}{dx}x^n=nx^{n-1}}",
                r"\lim_{x \to 0}\frac{\sin x}{x}=1",
                r"\begin{bmatrix}1&2\\3&4\end{bmatrix}",
                r"\sum_{n=1}^{100} n=5050",
                r"\underbrace{a+b}_{\text{sum}}+\overbrace{x+y}^{z}",
                r"\begin{aligned}x&=\textcolor{blue}{2}\\y&=\sqrt{\xcancel{2}}\end{aligned}",
            ] {
                let fragment = parse(ui.painter(), colors, expression)
                    .unwrap_or_else(|| panic!("{expression}"));
                assert!(fragment.width > 0. && fragment.above > 0. && fragment.below > 0.);
                assert!(
                    fragment
                        .parts
                        .iter()
                        .all(|s| s.visual_bounding_rect().is_finite())
                );
            }
            for expression in [
                r"\frac{1}",
                r"\begin{pmatrix}12\end{matrix}",
                r"\begin{matrix}1&2&3&4&5&6&7&8&9\end{matrix}",
                r"\input{file}",
                r"x^",
                &"x".repeat(257),
                &"{}".repeat(513),
                &r"\sqrt ".repeat(50),
            ] {
                assert!(parse(ui.painter(), colors, expression).is_none());
            }
        });
    }
}
