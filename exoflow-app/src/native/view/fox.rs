//! Kitsu is painted on an integer grid. Only pose or color changes upload a texture.
use super::*;
mod sprites;
mod stage;
mod studio;
use std::time::Duration;
use studio::Style;
pub(super) use studio::{COLORS, name, settings};

const SIDE: usize = 64;
const CLEAR: u8 = 0;
const INK: u8 = 1;
const FUR: u8 = 2;
const TINT: u8 = 3;
const SHADE: u8 = 4;
const TRIM: u8 = 5;
const CLOTH: u8 = 6;
const FOLD: u8 = 7;
const LIGHT: u8 = 8;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Face {
    #[default]
    Wink,
    Blink,
    Thinking,
    Happy,
}

#[derive(Default, PartialEq, Eq, Clone, Copy)]
struct Pose {
    face: Face,
    tail: i32,
    ear: i32,
    glance: i32,
}

struct Grid([u8; SIDE * SIDE]);

impl Grid {
    // Spans use half-open coordinates. Vertices are integral so the rounded
    // scanline edges stay crisp with nearest-neighbour sampling.
    fn rect(&mut self, color: u8, x: i32, y: i32, w: i32, h: i32) {
        let x = x as usize;
        for row in y..y + h {
            let start = row as usize * SIDE + x;
            self.0[start..start + w as usize].fill(color);
        }
    }

    fn poly(&mut self, color: u8, vertices: &[(i32, i32)]) {
        let top = vertices.iter().map(|v| v.1).min().unwrap();
        let bottom = vertices.iter().map(|v| v.1).max().unwrap();
        let mut cuts = [0; 16];
        for y in top..bottom {
            let mut count = 0;
            let (mut a, mut b) = vertices[vertices.len() - 1];
            for &(x, h) in vertices {
                if (b <= y) != (h <= y) {
                    let t = (y as f32 + 0.5 - b as f32) / (h - b) as f32;
                    cuts[count] = (a as f32 + t * (x - a) as f32).round() as i32;
                    count += 1;
                }
                (a, b) = (x, h);
            }
            cuts[..count].sort_unstable();
            for p in cuts[..count].as_chunks::<2>().0 {
                self.rect(color, p[0], y, p[1] - p[0], 1);
            }
        }
    }

    fn draw(pose: Pose) -> Self {
        let mut g = Self([CLEAR; SIDE * SIDE]);
        g.tail(pose.tail);
        g.ears(pose.ear);
        g.head();
        g.face(pose);
        g.hoodie();
        g
    }

    #[rustfmt::skip]
    fn tail(&mut self, swing: i32) {
        let tip = 30 + swing;
        self.poly(INK, &[
            (31,62), (13,62), (6,58), (1,49), (1,42), (4,36), (10,tip+1),
            (18,tip), (25,36),
        ]);
        self.poly(TRIM, &[
            (29,60), (13,60), (6,55), (3,48), (4,40), (11,tip+3), (18,tip+2),
            (24,36),
        ]);
        self.poly(SHADE, &[
            (27,54), (15,58), (9,55), (3,46), (4,39), (12,tip+2), (19,tip+1),
            (26,40),
        ]);
        self.poly(TINT, &[
            (21,53), (16,56), (9,53), (4,45), (5,39), (11,tip+2), (18,tip+1),
            (20,37),
        ]);
        self.poly(FUR, &[
            (17,47), (12,44), (12,48), (7,44), (5,39), (11,tip+2), (18,tip+1),
            (20,36), (13,38),
        ]);
        self.poly(SHADE, &[(9,50), (15,53), (14,50), (19,52), (21,47), (22,59), (14,60)]);
        self.poly(TRIM, &[
            (6,50), (8,54), (15,58), (12,55), (17,57), (21,54), (19,60),
            (12,59),
        ]);
        self.rect(INK, 2, 49, 2, 3);
        self.rect(INK, 5, 52, 1, 3);
    }

    #[rustfmt::skip]
    fn ears(&mut self, twitch: i32) {
        let left = 19 + twitch;
        self.poly(INK, &[
            (14,26), (11,25), (13,22), (11,17), (13,10), (left,3), (23,4),
            (34,17), (26,26), (18,30),
        ]);
        self.poly(INK, &[
            (40,16), (54,0), (56,0), (61,7), (63,15), (60,24), (62,22),
            (62,26), (56,30),
        ]);
        self.poly(FUR, &[
            (16,28), (13,24), (15,24), (12,16), (15,9), (left,5), (23,6),
            (33,17), (25,26),
        ]);
        self.poly(FUR, &[(42,16), (54,2), (56,2), (60,10), (61,17), (58,26), (49,25)]);
        self.poly(TINT, &[(14,17), (left,7), (23,7), (30,17), (23,23), (17,26)]);
        self.poly(TINT, &[(45,16), (55,4), (59,11), (60,18), (56,25)]);
        self.poly(SHADE, &[(17,16), (left+1,10), (26,15), (23,20), (20,17), (19,22)]);
        self.poly(SHADE, &[(49,15), (55,7), (57,12), (55,12), (57,18), (55,16), (54,22)]);
        self.poly(TRIM, &[(left+1,11), (26,16), (23,20), (23,17), (21,18)]);
        self.poly(TRIM, &[(51,16), (55,9), (54,18)]);
        self.rect(FUR, 18, 18, 2, 2);
        self.rect(FUR, 55, 15, 2, 2);
        self.rect(FUR, 56, 17, 2, 1);
    }

    #[rustfmt::skip]
    fn head(&mut self) {
        self.poly(INK, &[
            (14,36), (18,35), (16,31), (19,31), (23,22), (30,16), (28,14),
            (34,14), (37,10), (39,13), (47,13), (55,19), (59,26), (63,24),
            (61,29), (64,31), (61,33), (63,36), (54,42), (30,47), (18,42),
            (20,40),
        ]);
        self.poly(TINT, &[
            (17,37), (21,36), (18,33), (21,33), (25,23), (32,17), (30,15),
            (35,16), (37,13), (39,15), (47,15), (54,20), (58,28), (61,27),
            (59,30), (62,31), (59,33), (61,35), (54,40), (37,44), (21,41),
            (23,39),
        ]);
        self.poly(FUR, &[
            (19,37), (22,35), (21,32), (26,24), (33,18), (32,16), (37,18),
            (38,15), (43,18), (44,15), (49,17), (55,23), (57,30), (60,31),
            (57,33), (60,35), (52,38), (45,43), (28,41), (25,37),
        ]);
        self.poly(SHADE, &[(20,35), (22,34), (24,29), (24,34), (26,34), (23,37)]);
        self.rect(SHADE, 57, 30, 2, 2);
        for x in [27, 29, 31, 54, 56, 58] {
            self.rect(SHADE, x, 34, 1, 2);
        }
    }

    #[rustfmt::skip]
    fn face(&mut self,pose: Pose) {
        if pose.face == Face::Happy {
            for x in [30, 48] {
                self.poly(INK, &[(x,30), (x+4,25), (x+6,25), (x+10,30), (x+8,31), (x+5,28), (x+2,31)]);
            }
        } else if pose.face == Face::Blink {
            self.rect(INK, 30, 31, 7, 2);
            self.rect(INK, 48, 30, 7, 2);
        } else {
            let x = 31 + pose.glance;
            self.rect(INK, x, 27, 4, 7);
            self.rect(INK, x+1, 26, 2, 1);
            self.rect(LIGHT, x, 27, 1, 2);
            if pose.face == Face::Wink {
                self.poly(INK, &[(47,29), (53,25), (54,27), (50,29), (55,31), (54,33), (47,31)]);
            } else {
                self.rect(INK, 49+pose.glance, 25, 4, 7);
                self.rect(LIGHT, 49+pose.glance, 25, 1, 2);
                self.rect(INK, 48, 22, 5, 1);
            }
        }
        if pose.face == Face::Thinking {
            self.rect(INK, 40, 34, 4, 1);
        } else {
            self.poly(INK, &[
                (38,31), (40,33), (42,31), (44,33), (46,31), (46,33), (44,35),
                (42,33), (40,35), (38,33),
            ]);
        }
    }

    #[rustfmt::skip]
    fn hoodie(&mut self) {
        self.poly(INK, &[
            (23,47), (26,41), (34,39), (45,43), (52,39), (59,40), (62,46),
            (59,49), (63,56), (62,62), (56,64), (26,64), (20,61), (21,55),
            (25,50),
        ]);
        self.poly(CLOTH, &[
            (24,59), (25,53), (31,48), (27,45), (31,41), (39,42), (44,45),
            (52,41), (58,42), (60,45), (56,48), (61,56), (58,61), (34,62),
        ]);
        self.poly(FOLD, &[
            (24,55), (29,49), (36,52), (39,57), (41,48), (44,50), (46,56),
            (48,47), (55,45), (56,53), (60,57), (52,60), (26,60),
        ]);
        self.poly(INK, &[(25,48), (32,46), (39,48), (31,48), (27,50)]);
        self.poly(INK, &[(53,46), (60,47), (57,49)]);
        self.poly(TRIM, &[(28,43), (34,40), (39,41), (42,44), (35,42)]);
        self.poly(TRIM, &[(47,44), (54,40), (59,42), (53,42)]);
        self.poly(CLOTH, &[
            (23,56), (28,52), (28,55), (34,53), (31,51), (35,52), (36,55),
            (27,58), (23,60),
        ]);
        self.poly(INK, &[(35,51), (40,55), (39,57), (36,56)]);
        self.poly(CLOTH, &[(52,50), (56,52), (59,54), (60,57), (54,55)]);
        self.rect(TINT, 39, 44, 1, 7);
        self.rect(TINT, 50, 44, 1, 7);
        self.rect(LIGHT, 39, 49, 1, 2);
        self.rect(LIGHT, 50, 49, 1, 2);
        self.rect(TINT, 44, 50, 3, 1);
        self.rect(TINT, 42, 48, 1, 1);
        self.rect(TINT, 43, 49, 1, 1);
        self.rect(TINT, 42, 50, 1, 1);
        for x in [27, 47] {
            self.poly(INK, &[(x-2,60), (x+1,56), (x+9,55), (x+13,58), (x+14,62), (x+11,64), (x+1,64)]);
            self.poly(TINT, &[(x,60), (x+2,57), (x+8,57), (x+12,60), (x+11,62), (x+1,62)]);
            self.rect(FUR, x+3, 57, 6, 4);
            self.rect(FUR, x+1, 59, 10, 2);
            for offset in [3, 8] {
                self.rect(SHADE, x+offset, 60, 1, 2);
            }
        }
    }
}

fn pixels(pose: Pose, which: usize, style: &Style) -> egui::ColorImage {
    if which == 3 {
        return style.custom_image();
    }
    let accent = hex([0x10dd87, 0xf98096, 0x889eff][which]);
    let palette = [
        C::TRANSPARENT,
        mix(hex(0x060909), accent, 0.04),
        mix(C::WHITE, accent, 0.045),
        mix(C::WHITE, accent, 0.23),
        mix(C::WHITE, accent, 0.58),
        accent,
        mix(hex(0x101315), accent, 0.24),
        mix(hex(0x101315), accent, 0.10),
        C::WHITE,
    ];
    let pixels = Grid::companion(which, pose)
        .0
        .iter()
        .map(|v| palette[*v as usize])
        .collect();
    egui::ColorImage::new([SIDE, SIDE], pixels)
}

#[cfg(not(target_os = "android"))]
pub(crate) fn launcher_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/exoflow-256.png"))
        .expect("bundled ExoFlow icon")
}

#[derive(Default)]
pub(super) struct Pet {
    texture: Option<egui::TextureHandle>,
    painted: Option<(Pose, usize)>,
    studio: studio::Studio,
    style: Style,
    intro: Option<f64>,
    intro_texture: Option<egui::TextureHandle>,
    tapped: Option<f64>,
    activity: u8,
    next_activity: f64,
    working: bool,
}

impl Pet {
    pub(super) fn show(&mut self, ui: &Ui, r: Rect, c: Colors, thinking: bool) {
        if !c.pet || !ui.is_rect_visible(r) {
            return;
        }
        let (now, focused) = ui.input(|i| (i.time, i.focused));
        let response = ui.interact(r, ui.make_persistent_id("companion"), Sense::click());
        self.react(response, now, thinking);
        self.paint(ui, r, c, thinking, now, focused);
    }

    fn react(&mut self, response: Response, now: f64, thinking: bool) {
        let name = self.style.label();
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                response.enabled(),
                if thinking {
                    format!("{name} thinking")
                } else {
                    name.to_string()
                },
            )
        });
        if response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.tapped = Some(now);
        }
    }

    fn paint(&mut self, ui: &Ui, r: Rect, c: Colors, thinking: bool, now: f64, focused: bool) {
        let active = focused && ui.is_enabled();
        let motion = active && c.motion;
        let elapsed = self.tapped.map_or(2., |t| (now - t).max(0.));
        let mut pose = Pose::default();
        let mut image_rect = r;
        let mut delay = None;
        if motion && (self.working != thinking || now >= self.next_activity) {
            let mut seed = [0; 2];
            let _ = getrandom::fill(&mut seed);
            self.activity = (self.activity + 1 + seed[0] % 4) % 5;
            self.working = thinking;
            self.next_activity = now + if thinking { 3.5 } else { 5. } + f64::from(seed[1]) / 110.;
        }
        let beat = (now * 4.) as usize % 4;
        if elapsed < 1.25 {
            pose.face = Face::Happy;
            if motion {
                let beat = (elapsed as f32 * std::f32::consts::TAU * 2.).sin();
                pose.tail = (beat * 2.).round() as i32;
                image_rect = image_rect.translate(vec2(0., -beat.max(0.) * r.height() * 0.07));
                delay = Some(1. / 24.);
            } else if active {
                delay = Some(1.25 - elapsed);
            }
        } else if thinking {
            pose.face = Face::Thinking;
            if motion {
                pose.glance = [-1, 0, 1, 0][beat];
                pose.tail = [-2, 0, 2, 0][beat];
                pose.ear = if self.activity == 3 && beat == 0 {
                    1
                } else {
                    0
                };
                delay = Some(0.25);
            }
        } else if motion {
            let remaining = self.next_activity - now;
            if remaining > 1. {
                delay = Some(remaining - 1.);
            } else {
                let t = (1. - remaining) as f32;
                let wave = (t * std::f32::consts::PI).sin();
                match self.activity {
                    0 => {
                        pose.face = Face::Happy;
                        image_rect = r.translate(vec2(0., -wave * r.height() * 0.085));
                    }
                    1 => {
                        pose.face = Face::Thinking;
                        pose.glance = if t < 0.5 { -1 } else { 1 };
                        pose.ear = pose.glance;
                    }
                    2 => {
                        pose.face = Face::Blink;
                        image_rect.min.y += wave * r.height() * 0.055;
                    }
                    3 => {
                        pose.ear = if t < 0.5 { 1 } else { -1 };
                        pose.tail = pose.ear * 2;
                    }
                    _ if (0.2..0.36).contains(&t) || (0.6..0.76).contains(&t) => {
                        pose.face = Face::Blink
                    }
                    _ => {}
                }
                delay = Some(0.09);
            }
        }
        let which = self.style.which;
        if which == 3 {
            if motion && (thinking || pose.face == Face::Happy) {
                image_rect =
                    image_rect.translate(vec2(0., -[0., 1., 2., 1.][beat] * r.height() / 40.));
            }
            pose = Pose::default();
        }
        let key = Some((pose, which));
        let handle = self.texture.get_or_insert_with(|| {
            ui.ctx().load_texture(
                "companion",
                pixels(pose, which, &self.style),
                egui::TextureOptions::NEAREST,
            )
        });
        if self.painted.is_some() && self.painted != key {
            handle.set(
                pixels(pose, which, &self.style),
                egui::TextureOptions::NEAREST,
            );
        }
        self.painted = key;
        egui::Image::from_texture(&*handle).paint_at(ui, image_rect);
        if self.style.quiet {
            // Keep the body animated but avoid floating overlays.
        } else if elapsed < 1.25 {
            let travel = if motion { (elapsed / 1.25) as f32 } else { 0. };
            let size = (r.height() * 0.21).clamp(9., 24.);
            for i in [-1., 0., 1.] {
                let p = r.center()
                    + vec2(
                        i * r.width() * 0.37,
                        -r.height() * (0.5 + travel * 0.5) - if i == 0. { size * 0.5 } else { 0. },
                    );
                icon(
                    ui,
                    Rect::from_center_size(p, Vec2::splat(size)),
                    "\u{e87d}",
                    size,
                    hex(0xff6c91).gamma_multiply(1. - travel),
                );
            }
        } else if thinking && motion && which != 3 && matches!(self.activity, 1 | 2 | 4) {
            let u = r.width() / 32.;
            let p = ui.painter();
            let center = r.center() + vec2(3., 9.) * u;
            let rect =
                |offset: Vec2, size: Vec2| Rect::from_center_size(center + offset * u, size * u);
            if self.activity == 1 {
                // A tiny notebook computer with a moving cursor.
                p.rect_filled(rect(Vec2::ZERO, vec2(17., 10.)), 2, c.muted);
                p.rect_filled(rect(Vec2::ZERO, vec2(15., 8.)), 1, c.base);
                p.rect_filled(rect(vec2(0., 5.), vec2(21., 2.)), 0, c.muted);
                p.rect_filled(
                    rect(vec2(-5. + beat as f32 * 2., 0.), vec2(2., 3.)),
                    0,
                    c.accent,
                );
            } else if self.activity == 2 {
                let lens = center + vec2(beat as f32 * 1.5, -6.) * u;
                p.line_segment(
                    [lens, lens + vec2(6., 6.) * u],
                    Stroke::new(2. * u, c.accent),
                );
                p.circle(lens, 4. * u, c.glass, Stroke::new(1.4 * u, c.text));
            } else {
                for side in [-1., 1.] {
                    p.rect_filled(rect(vec2(side * 5., 0.), vec2(10., 9.)), 1, c.accent);
                    p.rect_filled(rect(vec2(side * 4.5, -1.), vec2(8., 8.)), 1, c.text);
                    for i in 0..3 {
                        p.rect_filled(
                            rect(vec2(side * 4.5, -3. + 2. * i as f32), vec2(5., 0.9)),
                            0,
                            if beat == i { c.accent } else { c.base },
                        );
                    }
                }
            }
        } else if thinking {
            let dot = (r.width() * 0.06).clamp(2., 4.);
            let bubble = pos2(r.right() - 3., r.top() - 3.);
            ui.painter().rect_filled(
                Rect::from_center_size(bubble, vec2(dot * 8., dot * 4.)),
                9,
                c.text,
            );
            ui.painter()
                .circle_filled(bubble + vec2(-dot * 3., dot * 2.), dot, c.text);
            for i in 0..3 {
                let bright = !motion || ((now * 2.) as usize % 3 == i);
                let x = bubble.x + (i as f32 - 1.) * dot * 1.85;
                ui.painter().rect_filled(
                    Rect::from_center_size(pos2(x, bubble.y), Vec2::splat(dot)),
                    0,
                    if bright { c.base } else { c.muted },
                );
            }
        }
        if let Some(seconds) = delay {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(seconds));
        }
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::*;

    #[test]
    fn reactions_change_the_sprite_and_keep_the_corners_clear() {
        let ink = Grid::draw(Pose::default()).0;
        for face in [Face::Happy, Face::Thinking, Face::Blink] {
            for t in [-1, 0, 1] {
                let sprite = Grid::draw(Pose {
                    face,
                    ear: t,
                    glance: t,
                    tail: 2 * t,
                });
                assert!(sprite.0 != ink);
                for i in [0, SIDE - 1, SIDE * (SIDE - 1), SIDE * SIDE - 1] {
                    assert_eq!(sprite.0[i], CLEAR);
                }
            }
        }
    }

    #[test]
    fn official_icons_match_the_supplied_artwork() {
        let desktop = launcher_icon();
        assert_eq!((desktop.width, desktop.height), (256, 256));
        let original = image::load_from_memory(include_bytes!("../../../assets/exoflow.png"))
            .unwrap()
            .to_rgb8();
        let android = image::load_from_memory(include_bytes!(
            "../../../packaging/android/res/mipmap-xxxhdpi/ic_launcher.png"
        ))
        .unwrap()
        .to_rgb8();
        assert_eq!(android.dimensions(), (192, 192));
        let pix = image::RgbaImage::from_raw(256, 256, desktop.rgba).unwrap();
        for icon in [android, image::DynamicImage::ImageRgba8(pix).to_rgb8()] {
            let scaled = image::imageops::resize(
                &original,
                icon.width(),
                icon.height(),
                image::imageops::FilterType::Triangle,
            );
            let difference: usize = scaled
                .iter()
                .zip(icon.iter())
                .map(|(a, b)| a.abs_diff(*b) as usize)
                .sum();
            assert!(difference < 12 * icon.len());
        }
    }
}
