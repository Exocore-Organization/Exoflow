use super::*;

pub(super) fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in [
        (
            "Roboto",
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/fonts/Roboto-Regular.ttf"
            ))
            .as_slice(),
        ),
        (
            "Medium",
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/fonts/Roboto-Medium.ttf"
            ))
            .as_slice(),
        ),
        (
            "Bold",
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/fonts/Roboto-Bold.ttf"
            ))
            .as_slice(),
        ),
        (
            "Material",
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/fonts/Material.otf"
            ))
            .as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), egui::FontData::from_static(bytes).into());
        let mut fallback = fonts.families[&FontFamily::Proportional].clone();
        fallback.insert(0, name.to_owned());
        fonts
            .families
            .insert(FontFamily::Name(name.into()), fallback);
    }
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "Roboto".into());
    ctx.set_fonts(fonts);
}

pub(super) fn font(n: f32) -> FontId {
    FontId::proportional(n)
}
pub(super) fn medium(n: f32) -> FontId {
    FontId::new(n, FontFamily::Name("Medium".into()))
}
pub(super) fn bold(n: f32) -> FontId {
    FontId::new(n, FontFamily::Name("Bold".into()))
}
pub(super) fn hex(rgb: u32) -> C {
    C::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}
pub(super) fn mix(a: C, b: C, t: f32) -> C {
    a.lerp_to_gamma(b, t)
}
#[derive(Clone, Copy)]
pub(super) struct Colors {
    pub modern: bool,
    pub dark: bool,
    pub accent: C,
    pub on_accent: C,
    pub glass: C,
    pub border: C,
    pub surface: C,
    pub base: C,
    pub text: C,
    pub muted: C,
    pub error: C,
    pub pet: bool,
    pub motion: bool,
    pub size: f32,
    pub syntax: u64,
    pub shell: u64,
}
impl Colors {
    pub fn load(ui: &Ui, settings: &Value) -> Self {
        let pref = &settings["mobileUi"];
        let dark = match pref["themeChoice"].as_str() {
            Some("dark") => true,
            Some("light") => false,
            _ => ui
                .ctx()
                .system_theme()
                .is_none_or(|t| t == egui::Theme::Dark),
        };
        let tone = |a, b| hex(if dark { a } else { b });
        #[cfg(target_os = "android")]
        let scale = crate::native_android::font_scale().clamp(0.85, 2.);
        #[cfg(not(target_os = "android"))]
        let scale = 1.;
        Self {
            modern: false,
            dark,
            // The old mobile accent remains intact in the shared preferences.
            // Original deliberately keeps its chrome monochrome in both modes.
            accent: tone(0xe4e4e4, 0x313131),
            on_accent: tone(0x161616, 0xffffff),
            glass: tone(0x272727, 0xececec),
            border: tone(0x383838, 0xdadada),
            surface: tone(0x1e1e1e, 0xffffff),
            base: tone(0x141414, 0xf7f7f7),
            text: tone(0xf5f5f5, 0x202020),
            muted: tone(0xb2b2b2, 0x606060),
            error: tone(0xffb2ad, 0x9b2b2a),
            pet: pref["petEnabled"] != false,
            motion: settings["reducedMotion"] != true,
            size: scale
                * [13., 15., 17., 19.][pref["chatTextSize"].as_u64().unwrap_or(1).min(3) as usize],
            syntax: pref["syntaxTheme"].as_u64().unwrap_or(0).min(4),
            shell: pref["shellStyle"].as_u64().unwrap_or(2).clamp(1, 5),
        }
    }
    pub fn apply(self, ui: &mut Ui) {
        let mut visuals = if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        visuals.panel_fill = self.base;
        visuals.window_fill = self.surface;
        visuals.extreme_bg_color = self.surface;
        visuals.weak_text_color = Some(self.muted);
        visuals.override_text_color = Some(self.text);
        visuals.selection.bg_fill = mix(self.surface, self.accent, 0.4);
        visuals.selection.stroke.color = self.text;
        visuals.hyperlink_color = self.accent;
        visuals.widgets.inactive.weak_bg_fill = self.glass;
        visuals.widgets.hovered.weak_bg_fill = mix(self.surface, self.accent, 0.22);
        visuals.widgets.active.weak_bg_fill = mix(self.surface, self.accent, 0.32);
        *ui.visuals_mut() = visuals;
        ui.spacing_mut().item_spacing = vec2(8., 8.);
        ui.spacing_mut().button_padding = vec2(11., 6.);
        ui.spacing_mut().interact_size.y = 34.;
        ui.style_mut()
            .text_styles
            .insert(egui::TextStyle::Body, font(15.));
        ui.style_mut()
            .text_styles
            .insert(egui::TextStyle::Button, medium(14.));
    }
}

pub(super) fn child(ui: &mut Ui, rect: Rect, id: &str) -> Ui {
    let mut out = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    out.set_clip_rect(ui.clip_rect().intersect(rect));
    out
}
pub(super) fn section(r: Rect, top: f32, height: f32) -> Rect {
    Rect::from_min_size(r.min + vec2(0., top), vec2(r.width(), height))
}
pub(super) fn left_pad(mut r: Rect, n: f32) -> Rect {
    r.min.x += n;
    r
}
pub(super) fn line(ui: &Ui, r: Rect, s: &str, f: FontId, color: C) {
    if !r.is_positive() {
        return;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(s.to_owned(), f, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width());
    let galley = ui.painter().layout_job(job);
    let pos = pos2(r.left(), r.center().y - galley.size().y / 2.);
    ui.painter().with_clip_rect(r).galley(pos, galley, color);
}
pub(super) fn center_text(ui: &Ui, r: Rect, s: &str, f: FontId, color: C) {
    ui.painter()
        .with_clip_rect(r)
        .text(r.center(), Align2::CENTER_CENTER, s, f, color);
}
pub(super) fn icon(ui: &Ui, r: Rect, s: &str, size: f32, color: C) {
    center_text(
        ui,
        r,
        s,
        FontId::new(size, FontFamily::Name("Material".into())),
        color,
    );
}
pub(super) fn button(ui: &Ui, r: Rect, label: &str, fill: C, border: C, radius: u8) -> Response {
    let response = ui.interact(r, ui.make_persistent_id(label), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    ui.painter().rect(
        r,
        radius,
        fill,
        Stroke::new(
            1.,
            if response.has_focus() {
                ui.visuals().hyperlink_color
            } else {
                border
            },
        ),
        egui::StrokeKind::Inside,
    );
    if response.hovered() || response.is_pointer_button_down_on() {
        ui.painter().rect_filled(
            r,
            radius,
            if ui.visuals().dark_mode {
                C::from_white_alpha(15)
            } else {
                C::from_black_alpha(10)
            },
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
pub(super) fn icon_button(
    ui: &Ui,
    r: Rect,
    label: &str,
    glyph: &str,
    color: C,
    fill: C,
    border: C,
) -> Response {
    let resp = button(ui, r, label, fill, border, 30);
    icon(ui, r, glyph, 24., color);
    resp.on_hover_text(label)
}
