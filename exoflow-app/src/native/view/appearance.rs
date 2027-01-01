//! App-only UI preferences. The TUI's palette and provider config never change.
use super::*;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub(super) struct Preferences {
    path: Option<PathBuf>,
    modern: bool,
    syntax: Option<u64>,
    error: bool,
    pub(super) icons: u8,
    pub(super) color: u8,
    pub(super) custom: Option<u32>,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            path: None,
            modern: true,
            syntax: None,
            error: false,
            icons: 0,
            color: 0,
            custom: None,
        }
    }
}

impl Preferences {
    pub(super) fn load(&mut self, root: &Path) {
        if self.path.is_some() {
            return;
        }
        let path = root.join("appearance.json");
        if path
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() < 2048)
            && let Ok(raw) = fs::read(&path)
            && let Ok(data) = serde_json::from_slice::<Value>(&raw)
            && data["version"] == 1
        {
            self.color = data["color"]
                .as_u64()
                .filter(|n| *n <= 7)
                .unwrap_or_default() as u8;
            self.icons = data["icons"]
                .as_u64()
                .filter(|n| *n <= 2)
                .unwrap_or_default() as u8;
            self.custom = data["custom"]
                .as_u64()
                .filter(|n| *n <= 0xffffff)
                .map(|n| n as u32);
            self.modern = data["style"] != "original";
            self.syntax = data["syntax"].as_u64().filter(|v| *v <= 28);
        }
        self.path = Some(path);
    }
    pub(super) fn palette_name(&self) -> &'static str {
        if self.color == 0 {
            if self.modern { "2027" } else { "Original" }
        } else {
            PALETTE[self.color as usize].0
        }
    }
    pub(super) fn choose(&mut self, color: u8, icons: u8, custom: Option<u32>) {
        let prev = (self.color, self.icons, self.custom);
        (self.color, self.icons, self.custom) = (color, icons, custom);
        self.error = self.persist(self.modern, self.syntax).is_err();
        if self.error {
            (self.color, self.icons, self.custom) = prev;
        }
    }
    pub(super) fn swatch(&self, i: usize, dark: bool) -> C {
        let (_, a, b) = PALETTE[i];
        if i == 7 {
            hex(self.custom.unwrap_or(a))
        } else if i == 0 && self.modern {
            hex(if dark { 0xffd684 } else { 0x88500b })
        } else {
            hex(if dark { a } else { b })
        }
    }
    fn persist(&mut self, modern: bool, syntax: Option<u64>) -> io::Result<()> {
        let path = self
            .path
            .as_ref()
            .ok_or_else(|| io::Error::other("No profile"))?;
        let mut f = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        let data = json!({"version":1,"style":if modern{"2027"}else{"original"},"syntax":syntax,"color":self.color,"icons":self.icons,"custom":self.custom});
        f.write_all(&serde_json::to_vec(&data)?)?;
        f.as_file().sync_all()?;
        f.persist(path)?;
        self.modern = modern;
        self.syntax = syntax;
        Ok(())
    }
}

pub(super) const PALETTE: [(&str, u32, u32); 8] = [
    ("Auto", 0xe4e4e4, 0x313131),
    ("Mist", 0xa6beff, 0x445da0),
    ("Teal", 0x80c9ee, 0x176487),
    ("Dusk", 0xceaff5, 0x7a4798),
    ("Aqua", 0x8ed7cb, 0x166e63),
    ("Amber", 0xf0bd85, 0x8c5514),
    ("Rose", 0xffa8bd, 0x973654),
    ("Custom", 0x94caf8, 0x26598b),
];
impl View {
    pub(super) fn colors(&self, ui: &Ui, state: &Value) -> Colors {
        let mut c = Colors::load(ui, state);
        c.modern = self.prefs.modern;
        c.syntax = self.prefs.syntax.unwrap_or(c.syntax);
        if c.modern {
            let tone = |d, l| hex(if c.dark { d } else { l });
            c.accent = tone(0xffd684, 0x88500b);
            c.on_accent = tone(0x261c0d, 0xffffff);
            c.base = tone(0x0e111b, 0xfffaf0);
            c.surface = tone(0x181c29, 0xffffff);
            c.glass = tone(0x222838, 0xf5ead8);
            c.border = tone(0x3f4350, 0xddd1bf);
            c.text = tone(0xfff9ef, 0x231f1b);
            c.muted = tone(0xbec3d3, 0x655d55);
        }
        if self.prefs.color != 0 {
            let raw = self.prefs.swatch(self.prefs.color as usize, c.dark);
            let luminance =
                (raw.r() as f32 * 0.213 + raw.g() as f32 * 0.715 + raw.b() as f32 * 0.072) / 255.;
            let tint = if c.dark {
                mix(
                    raw,
                    C::WHITE,
                    ((0.7 - luminance) / (1. - luminance).max(0.001)).max(0.),
                )
            } else {
                mix(raw, C::BLACK, (1. - 0.365 / luminance.max(0.001)).max(0.))
            };
            c.accent = tint;
            c.on_accent = if c.dark { hex(0x101320) } else { C::WHITE };
            c.base = mix(
                if c.dark { hex(0x111217) } else { hex(0xfafafd) },
                tint,
                0.075,
            );
            c.surface = mix(
                if c.dark { hex(0x1d1e25) } else { C::WHITE },
                tint,
                if c.dark { 0.093 } else { 0.02 },
            );
            c.glass = mix(c.surface, tint, 0.095);
            c.border = mix(c.surface, tint, 0.23);
            c.text = if c.dark { hex(0xf2f3fa) } else { hex(0x1a1c26) };
            c.muted = mix(c.base, c.text, 0.70);
        }
        c
    }
    pub(super) fn save_syntax(&mut self, ui: &Ui, id: u64) -> bool {
        self.prefs.error = self.prefs.persist(self.prefs.modern, Some(id)).is_err();
        if self.prefs.error {
            self.notice = "Could not save app preferences.".into();
        }
        ui.ctx().request_repaint();
        !self.prefs.error
    }
}

pub(super) fn chooser(app: &mut Native, ui: &mut Ui, c: Colors) {
    ui.label(RichText::new("App theme").font(medium(15.)));
    ui.columns(2, |col| {
        for (i, theme) in ["Original", "2027"].into_iter().enumerate() {
            let ui = &mut col[i];
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.), Sense::hover());
            let sel = c.modern == (i == 1);
            let (bg, fg) = if i == 0 {
                (hex(0x171717), hex(0xf5f5f5))
            } else {
                (hex(0x181c29), hex(0xffd684))
            };
            if button(ui, r, theme, bg, if sel { c.accent } else { c.border }, 16).clicked() {
                let p = &mut app.view.prefs;
                p.error = p.persist(i == 1, p.syntax).is_err();
                ui.ctx().request_repaint();
            }
            let inner = r.shrink2(vec2(12., 8.));
            if i == 1 {
                festive::preview(ui.painter(), inner.min + vec2(15., 13.), fg);
            } else {
                ui.painter()
                    .circle_filled(inner.min + vec2(8., 14.), 7., fg);
                ui.painter().rect_filled(
                    Rect::from_min_size(inner.min + vec2(21., 8.), vec2(38., 12.)),
                    6,
                    fg.gamma_multiply(0.45),
                );
            }
            if sel {
                icon(
                    ui,
                    Rect::from_center_size(inner.right_top() + vec2(-6., 9.), Vec2::splat(20.)),
                    "\u{e5ca}",
                    18.,
                    fg,
                );
            }
            line(ui, section(inner, 30., 24.), theme, medium(15.), fg);
        }
    });
    if app.view.prefs.error {
        ui.colored_label(
            c.error,
            "Could not save preferences. Check storage permissions.",
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_style_uses_2027_without_overwriting_other_preferences() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("appearance.json"),
            r#"{"version":1,"syntax":7}"#,
        )
        .unwrap();
        let mut prefs = Preferences::default();
        prefs.load(dir.path());
        assert!(prefs.modern);
        assert_eq!(prefs.syntax, Some(7));
    }

    #[test]
    fn independent_preferences_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = Preferences::default();
        p.load(dir.path());
        assert_eq!(p.palette_name(), "2027");
        p.persist(false, None).unwrap();
        let mut original = Preferences::default();
        original.load(dir.path());
        assert_eq!(original.palette_name(), "Original");
        p.persist(true, Some(17)).unwrap();
        let mut q = Preferences::default();
        q.load(dir.path());
        assert!(q.modern);
        assert_eq!(q.syntax, Some(17));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
