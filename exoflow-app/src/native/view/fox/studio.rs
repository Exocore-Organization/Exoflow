//! A private, bounded pixel editor. Only colour indices are stored, no executable packs.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub(in super::super) const COLORS: [u32; 12] = [
    0, 0x151423, 0xffffff, 0x97a3bf, 0x5be6a1, 0x178368, 0x76ccff, 0x5441b4, 0xff91ba, 0xec434e,
    0xffa552, 0xffe97e,
];
const N: usize = 16;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Style {
    version: u8,
    pub(super) which: usize,
    pub(super) quiet: bool,
    pub(super) size: u16,
    custom: bool,
    pub(super) position: f32,
    art: Vec<u8>,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            version: 1,
            which: 0,
            quiet: false,
            size: 100,
            custom: false,
            position: 0.14,
            art: vec![0; N * N],
        }
    }
}
impl Style {
    fn valid(&self) -> bool {
        self.version == 1
            && self.which <= 3
            && (50..=250).contains(&self.size)
            && (0.0..=1.0).contains(&self.position)
            && self.art.len() == N * N
            && self.art.iter().all(|&n| (n as usize) < COLORS.len())
            && (self.which != 3 || self.has_art())
    }
    fn has_art(&self) -> bool {
        self.art.iter().any(|&i| i != 0)
    }
    pub(super) fn label(&self) -> &'static str {
        ["Kitsu", "Mochi", "Pip", "Custom"][self.which]
    }
    pub(super) fn custom_image(&self) -> egui::ColorImage {
        egui::ColorImage::new(
            [N, N],
            self.art
                .iter()
                .map(|&n| {
                    if n == 0 {
                        C::TRANSPARENT
                    } else {
                        hex(COLORS[n as usize])
                    }
                })
                .collect(),
        )
    }
}
#[derive(Default)]
pub(super) struct Studio {
    file: Option<PathBuf>,
    thumbnails: [Option<egui::TextureHandle>; 4],
    editor: Option<Canvas>,
    changed: bool,
    error: bool,
}
struct Canvas {
    pixels: Vec<u8>,
    undo: Vec<Vec<u8>>,
    ink: u8,
    prev: Option<(usize, usize)>,
}
impl Canvas {
    fn checkpoint(&mut self) {
        if self.undo.len() >= 32 {
            self.undo.remove(0);
        }
        self.undo.push(self.pixels.clone());
    }
    fn stroke(&mut self, x: usize, y: usize) {
        if self.prev.is_none() {
            self.checkpoint();
        }
        let (a, b) = self.prev.unwrap_or((x, y));
        let steps = x.abs_diff(a).max(y.abs_diff(b)).max(1);
        for t in 0..=steps {
            let interp = |a: usize, x: usize| (a * (steps - t) + x * t + steps / 2) / steps;
            self.pixels[interp(a, x) + N * interp(b, y)] = self.ink;
        }
        self.prev = Some((x, y));
    }
}
impl Pet {
    pub(in super::super) fn load(&mut self, root: &Path) {
        if self.studio.file.is_some() {
            return;
        }
        let file = root.join("pet.json");
        if file
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() < 2048)
            && let Ok(bytes) = fs::read(&file)
            && let Ok(style) = serde_json::from_slice::<Style>(&bytes)
            && style.valid()
        {
            self.style = style;
        }
        self.studio.file = Some(file);
    }
    fn save(&self) -> io::Result<()> {
        let p = self
            .studio
            .file
            .as_ref()
            .ok_or_else(|| io::Error::other("No profile"))?;
        let mut f = tempfile::NamedTempFile::new_in(p.parent().unwrap())?;
        f.write_all(&serde_json::to_vec(&self.style)?)?;
        f.as_file().sync_all()?;
        f.persist(p)?;
        Ok(())
    }
    pub(super) fn persist(&mut self) {
        self.studio.error = self.save().is_err();
        self.studio.changed = false;
    }
}
impl Pet {
    fn thumbnail(&mut self, ui: &Ui, i: usize, rect: Rect, enabled: bool) {
        let texture = self.studio.thumbnails[i].get_or_insert_with(|| {
            ui.ctx().load_texture(
                format!("pet-{i}"),
                pixels(Pose::default(), i, &self.style),
                egui::TextureOptions::NEAREST,
            )
        });
        let sprite = egui::Image::from_texture(&*texture);
        if enabled {
            sprite.paint_at(ui, rect);
        } else {
            sprite.tint(C::from_white_alpha(90)).paint_at(ui, rect);
        }
    }

    pub(in super::super) fn shortcut(&mut self, ui: &Ui, r: Rect, c: Colors) -> bool {
        let label = "Change pet";
        let response = button(ui, r, label, mix(c.glass, c.text, 0.07), c.border, 20);
        let center = r.left_center() + vec2(r.height() / 2., 0.);
        let image = Rect::from_center_size(center, Vec2::splat(r.height() * 0.7));
        self.thumbnail(ui, self.style.which, image, c.pet);
        if r.width() > r.height() {
            let mut caption = r;
            caption.min.x += r.height();
            line(ui, caption, label, medium(12.), c.text);
        }
        let name = if c.pet { self.style.label() } else { "Off" };
        response
            .on_hover_text(format!("{label} · {name}"))
            .clicked()
    }
}

pub(in super::super) fn name(view: &View) -> &'static str {
    view.pet.style.label()
}

pub(in super::super) fn settings(app: &mut Native, ui: &mut Ui, c: Colors) {
    let pet = &mut app.view.pet;
    let mut enable = c.pet;
    ui.spacing_mut().item_spacing.y = 8.;
    if pet.studio.error {
        ui.colored_label(c.error, "Could not save the pet. Check local storage.");
    }
    if let Some(board) = &mut pet.studio.editor {
        if let Some(save) = editor(board, ui, c) {
            let board = pet.studio.editor.take().unwrap();
            if !save {
                return;
            }
            pet.style.art = board.pixels;
            pet.style.which = 3;
            pet.texture = None;
            pet.studio.thumbnails[3] = None;
            pet.studio.changed = true;
            enable = true;
        } else {
            return;
        }
    } else {
        gallery(pet, ui, c, &mut enable);
        Frame::new().fill(c.surface).corner_radius(19).inner_margin(13).show(ui,|ui|{
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Chat size").font(medium(16.)));
            let index=if pet.style.custom{3}else{match pet.style.size{75=>0,150=>2,_=>1}};
            if let Some(i)=super::super::settings::segments(ui,c,&["Small","Standard","Large","Custom"],index){
                pet.style.custom=i==3;
                if i!=3{pet.style.size=[75,100,150][i];}
                pet.studio.changed=true;
            }
            let h=if pet.style.custom{134.}else{86.};
            let (box_rect,_)=ui.allocate_exact_size(vec2(ui.available_width(),h),Sense::hover());
            let sz=(pet.style.size as f32 *0.46).min(box_rect.width());
            let r=Rect::from_center_size(box_rect.center_bottom()-vec2(0.,sz/2.+4.),Vec2::splat(sz));
            ui.painter().hline(r.left()..=r.right(),r.bottom(),Stroke::new(2.,c.border));
            pet.show(ui,r,Colors{pet:true,..c},false);
            if pet.style.custom{
                ui.spacing_mut().slider_width=(ui.available_width()-74.).max(40.);
                if ui.add(egui::Slider::new(&mut pet.style.size,50..=250).step_by(5.).suffix("%")).changed(){pet.studio.changed=true;}
            }
            let (row,_)=ui.allocate_exact_size(vec2(ui.available_width(),44.),Sense::hover());
            if button(ui,row,"Quiet mode",C::TRANSPARENT,C::TRANSPARENT,12).clicked(){
                pet.style.quiet = !pet.style.quiet;
                pet.studio.changed=true;
            }
            line(ui,row,"Quiet mode",medium(15.),c.text);
            super::super::settings::switch(ui,row,c,pet.style.quiet);
            ui.label(RichText::new("Hide bubbles and floating reactions. Drag the pet sideways in chat to move it.").color(c.muted).font(font(13.)));
        });
    }
    if pet.studio.changed && !ui.input(|i| i.pointer.any_down()) {
        pet.persist();
    }
    if enable != c.pet {
        let mut prefs = app.state["mobileUi"].clone();
        if !prefs.is_object() {
            prefs = json!({});
        }
        prefs["petEnabled"] = json!(enable);
        app.dispatch(json!({"op":"preferences","mobileUi":prefs}));
    }
}
fn gallery(pet: &mut Pet, ui: &mut Ui, c: Colors, enable: &mut bool) {
    let has = pet.style.has_art();
    let columns = if ui.available_width() < 230. { 2 } else { 3 };
    let w = ((ui.available_width() - 8. * (columns - 1) as f32) / columns as f32).floor();
    let labels = [
        "Kitsu",
        "Mochi",
        "Pip",
        "Custom",
        if has { "Edit pet" } else { "Draw pet" },
        "None",
    ];
    let items = if has {
        &[0, 1, 2, 3, 4, 5][..]
    } else {
        &[0, 1, 2, 4, 5][..]
    };
    for row in items.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            for &i in row {
                let (r, _) = ui.allocate_exact_size(vec2(w, 96.), Sense::hover());
                let on = if *enable {
                    i == pet.style.which
                } else {
                    i == 5
                };
                if button(
                    ui,
                    r,
                    labels[i],
                    if on {
                        mix(c.surface, c.accent, 0.1)
                    } else {
                        c.surface
                    },
                    if on { c.accent } else { c.border },
                    16,
                )
                .clicked()
                {
                    if i == 4 {
                        pet.studio.editor = Some(Canvas {
                            pixels: pet.style.art.clone(),
                            ink: 4,
                            undo: vec![],
                            prev: None,
                        });
                    } else {
                        *enable = i != 5;
                        if *enable {
                            pet.style.which = i;
                            pet.studio.changed = true;
                        }
                    }
                }
                let image = Rect::from_center_size(r.center() - vec2(0., 11.), Vec2::splat(54.));
                if i < 4 {
                    pet.thumbnail(ui, i, image, true);
                } else {
                    icon(
                        ui,
                        image,
                        if i == 4 { "\u{e3c9}" } else { "\u{e15b}" },
                        26.,
                        c.muted,
                    );
                }
                center_text(
                    ui,
                    section(r, 65., 24.),
                    labels[i],
                    medium(13.5),
                    if on { c.accent } else { c.muted },
                );
            }
        });
    }
}
fn editor(board: &mut Canvas, ui: &mut Ui, c: Colors) -> Option<bool> {
    let mut decision = None;
    ui.horizontal_wrapped(|ui| {
        if ui.button("Cancel").clicked() {
            decision = Some(false);
        }
        if ui
            .add_enabled(
                board.pixels.iter().any(|&v| v != 0),
                egui::Button::new("Use my pet"),
            )
            .clicked()
        {
            decision = Some(true);
        }
    });
    ui.label(
        RichText::new("Tap or drag to paint. The checkerboard stays transparent.")
            .font(font(14.))
            .color(c.muted),
    );
    let sz = (ui.available_width().min(352.) / N as f32).floor().max(1.);
    let (r, response) = ui.allocate_exact_size(Vec2::splat(sz * N as f32), Sense::click_and_drag());
    if (response.clicked() || response.dragged() || response.is_pointer_button_down_on())
        && let Some(pt) = response.interact_pointer_pos()
        && r.contains(pt)
    {
        let d = (pt - r.min) / sz;
        board.stroke((d.x as usize).min(N - 1), (d.y as usize).min(N - 1));
    }
    if !response.is_pointer_button_down_on() {
        board.prev = None;
    }
    for (i, &n) in board.pixels.iter().enumerate() {
        let (x, y) = (i % N, i / N);
        let pos = r.min + vec2(x as f32, y as f32) * sz;
        let ink = if n == 0 {
            if (x + y) % 2 == 0 { c.glass } else { c.border }
        } else {
            hex(COLORS[n as usize])
        };
        ui.painter()
            .rect_filled(Rect::from_min_size(pos, Vec2::splat(sz)), 0, ink);
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(4.);
        for (i, &rgb) in COLORS.iter().enumerate() {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(36.), Sense::hover());
            if button(
                ui,
                r,
                &format!("Paint {i}"),
                c.surface,
                if i == board.ink as usize {
                    c.accent
                } else {
                    c.border
                },
                18,
            )
            .clicked()
            {
                board.ink = i as u8;
            }
            if i == 0 {
                icon(ui, r, "\u{e14c}", 19., c.text);
            } else {
                ui.painter().circle_filled(r.center(), 13., hex(rgb));
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(!board.undo.is_empty(), egui::Button::new("Undo"))
            .clicked()
        {
            board.pixels = board.undo.pop().unwrap();
        }
        if ui.button("Clear").clicked() {
            board.checkpoint();
            board.pixels.fill(0);
        }
    });
    decision
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn art_persists_and_invalid_pixels_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let mut pet = Pet::default();
        pet.load(dir.path());
        pet.style.which = 3;
        pet.style.art[185] = 5;
        pet.style.size = 250;
        pet.save().unwrap();
        let mut other = Pet::default();
        other.load(dir.path());
        assert_eq!(other.style.custom_image().pixels()[185], hex(COLORS[5]));
        assert_eq!(other.style.size, 250);
        other.style.art[0] = 255;
        assert!(!other.style.valid());
        other.style.art.clear();
        assert!(!other.style.valid());
    }
    #[test]
    fn fast_diagonal_swipes_have_no_gaps() {
        let mut b = Canvas {
            pixels: vec![0; 256],
            undo: vec![],
            ink: 6,
            prev: None,
        };
        b.stroke(15, 0);
        b.stroke(0, 15);
        for x in 0..16 {
            assert_eq!(b.pixels[x + (15 - x) * 16], 6);
        }
        assert_eq!(b.undo.len(), 1);
    }
}

impl Pet {
    pub(in super::super) fn approve_design(&mut self, pixels: Vec<u8>) -> bool {
        let old = self.style.clone();
        self.style.art = pixels;
        self.style.which = 3;
        if !self.style.valid() || self.save().is_err() {
            self.style = old;
            return false;
        }
        self.studio.thumbnails[3] = None;
        self.studio.editor = None;
        self.texture = None;
        true
    }
}
