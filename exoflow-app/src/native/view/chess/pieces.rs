//! ExoFlow's six silhouettes. Rasterize once at 2x, then reuse across themes and boards.
use super::*;

const N: usize = 128;
#[derive(Default)]
pub(super) struct Pieces([Option<egui::TextureHandle>; 12]);

impl Pieces {
    pub(super) fn paint(&mut self, ui: &Ui, rect: Rect, piece: char) {
        let Some(i) = "KQRBNPkqrbnp".find(piece) else {
            return;
        };
        let tex = self.0[i].get_or_insert_with(|| {
            ui.ctx().load_texture(
                format!("chess-{piece}"),
                render(piece),
                egui::TextureOptions::LINEAR,
            )
        });
        egui::Image::from_texture(&*tex).paint_at(ui, rect);
    }
}

struct Art(Vec<u8>);

impl Art {
    fn polygon(&mut self, points: &[(i32, i32)]) {
        let mut edges = Vec::with_capacity(points.len());
        for y in 0..N {
            let h = (y as f32 + 0.5) / 2.;
            edges.clear();
            let mut prev = points[points.len() - 1];
            for &pt in points {
                if (pt.1 as f32 > h) != (prev.1 as f32 > h) {
                    let x = prev.0 as f32
                        + (pt.0 - prev.0) as f32 * (h - prev.1 as f32) / (pt.1 - prev.1) as f32;
                    edges.push((x * 2.).round() as usize);
                }
                prev = pt;
            }
            edges.sort_unstable();
            for pair in edges.as_chunks::<2>().0 {
                self.0[y * N + pair[0]..y * N + pair[1]].fill(1);
            }
        }
    }
    fn spot(&mut self, x: i32, y: i32, r: i32, kind: u8) {
        for j in (y - r) * 2..=(y + r) * 2 {
            for i in (x - r) * 2..=(x + r) * 2 {
                if (i - 2 * x).pow(2) + (j - 2 * y).pow(2) <= 4 * r * r {
                    self.0[j as usize * N + i as usize] = kind;
                }
            }
        }
    }
    fn cut(&mut self, points: &[(i32, i32)]) {
        for p in points.windows(2) {
            let (x, y) = p[0];
            let (dx, dy) = (p[1].0 - x, p[1].1 - y);
            let n = dx.abs().max(dy.abs()).max(1);
            for t in 0..=n {
                self.spot(x + t * dx / n, y + t * dy / n, 1, 2);
            }
        }
    }
}

fn render(piece: char) -> egui::ColorImage {
    let mut a = Art(vec![0; N * N]);
    let p = piece.to_ascii_lowercase();
    let edge = if p == 'p' { 15 } else { 11 };
    a.polygon(&[
        (edge, 57),
        (edge, 54),
        (edge + 3, 50),
        (edge + 5, 49),
        (edge + 5, 46),
        (59 - edge, 46),
        (59 - edge, 49),
        (61 - edge, 50),
        (64 - edge, 54),
        (64 - edge, 57),
    ]);
    match p {
        'k' => {
            a.polygon(&[
                (29, 5),
                (35, 5),
                (35, 10),
                (41, 10),
                (41, 14),
                (35, 14),
                (35, 21),
                (42, 17),
                (48, 17),
                (52, 20),
                (53, 26),
                (50, 32),
                (45, 37),
                (43, 46),
                (21, 46),
                (19, 37),
                (14, 32),
                (11, 26),
                (12, 20),
                (16, 17),
                (22, 17),
                (29, 21),
                (29, 14),
                (23, 14),
                (23, 10),
                (29, 10),
            ]);
            a.cut(&[(19, 35), (26, 33), (38, 33), (45, 35)]);
            a.cut(&[(22, 19), (29, 24), (32, 31), (35, 24), (42, 19)]);
        }
        'q' => {
            a.polygon(&[
                (9, 18),
                (22, 30),
                (20, 13),
                (29, 28),
                (32, 10),
                (35, 28),
                (44, 13),
                (42, 30),
                (55, 18),
                (46, 39),
                (44, 47),
                (20, 47),
                (18, 39),
            ]);
            for (x, y) in [(9, 17), (20, 12), (32, 8), (44, 12), (55, 17)] {
                a.spot(x, y, 3, 1);
            }
            a.cut(&[(18, 37), (25, 35), (39, 35), (46, 37)]);
        }
        'r' => {
            a.polygon(&[
                (14, 11),
                (22, 11),
                (22, 18),
                (28, 18),
                (28, 11),
                (36, 11),
                (36, 18),
                (42, 18),
                (42, 11),
                (50, 11),
                (50, 23),
                (44, 29),
                (44, 42),
                (48, 46),
                (16, 46),
                (20, 42),
                (20, 29),
                (14, 23),
            ]);
            a.cut(&[(15, 23), (49, 23)]);
            a.cut(&[(20, 29), (44, 29)]);
        }
        'b' => {
            a.polygon(&[
                (32, 9),
                (43, 21),
                (46, 27),
                (45, 32),
                (39, 38),
                (40, 42),
                (47, 46),
                (17, 46),
                (24, 42),
                (25, 38),
                (19, 32),
                (18, 27),
                (21, 21),
            ]);
            a.spot(32, 9, 4, 1);
            a.cut(&[(31, 28), (40, 18)]);
            a.cut(&[(22, 34), (42, 34)]);
        }
        'n' => {
            a.polygon(&[
                (17, 46),
                (22, 40),
                (30, 35),
                (32, 29),
                (21, 34),
                (16, 38),
                (10, 35),
                (10, 30),
                (19, 19),
                (22, 12),
                (27, 15),
                (32, 8),
                (35, 13),
                (41, 14),
                (48, 20),
                (51, 27),
                (53, 37),
                (51, 46),
            ]);
            a.cut(&[(35, 14), (42, 21), (45, 29), (45, 39)]);
            a.spot(24, 22, 2, 2);
            a.spot(14, 31, 1, 2);
            a.cut(&[(32, 29), (35, 26)]);
        }
        _ => {
            a.polygon(&[
                (26, 27),
                (38, 27),
                (38, 37),
                (41, 43),
                (45, 47),
                (19, 47),
                (23, 43),
                (26, 37),
            ]);
            a.spot(32, 22, 10, 1);
            a.polygon(&[(23, 32), (41, 32), (41, 36), (23, 36)]);
            a.cut(&[(24, 35), (40, 35)]);
        }
    }
    if matches!(p, 'b' | 'k' | 'q' | 'r') {
        a.cut(&[(21, 41), (43, 41)]);
    }
    a.cut(&[(edge + 5, 47), (59 - edge, 47)]);
    a.cut(&[(edge + 3, 51), (61 - edge, 51)]);
    let white = piece.is_ascii_uppercase();
    let outline = hex(0x141824);
    let mut pixels = vec![C::TRANSPARENT; N * N];
    for y in 4..N - 4 {
        for x in 4..N - 4 {
            let i = y * N + x;
            let glow = ((x as f32 - 52.) / 56.).powi(2).min(1.);
            let tint = glow * 0.8 + 0.2 * y as f32 / N as f32;
            pixels[i] = match a.0[i] {
                1 if white => mix(hex(0xfffdf6), hex(0xbac4cd), tint),
                1 => mix(hex(0x515867), hex(0x171b26), tint),
                2 if !white => hex(0x9199a5),
                2 => outline,
                _ if (y - 3..=y + 3)
                    .any(|j| a.0[j * N + x - 2..=j * N + x + 2].iter().any(|v| *v != 0)) =>
                {
                    outline
                }
                _ => continue,
            };
        }
    }
    egui::ColorImage::new([N, N], pixels)
}
