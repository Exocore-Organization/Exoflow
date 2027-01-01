use super::*;
impl Pet {
    pub(in super::super) fn launch(&mut self, ui: &Ui, c: Colors) {
        let (now, skip) = ui.input(|i| {
            (
                i.time,
                i.pointer.any_down()
                    || i.events
                        .iter()
                        .any(|e| matches!(e, egui::Event::Key { pressed: true, .. })),
            )
        });
        let start = *self.intro.get_or_insert(now);
        if start < 0. {
            return;
        }
        let t = ((now - start) as f32 / 0.96).clamp(0., 1.);
        if skip || !c.motion || t >= 1. {
            self.intro_texture = None;
            self.intro = Some(-2.);
            return;
        }
        let rect = ui.clip_rect();
        let center = rect.center();
        let mut p = ui
            .ctx()
            .layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("pet launch"),
            ))
            .with_clip_rect(rect);
        p.set_opacity(((1. - t) * 4.).min(1.));
        p.rect_filled(rect, 0, c.base);
        let u = (t / 0.58).min(1.);
        let bounce = (std::f32::consts::PI * u).sin();
        let offset = vec2(-72. * (1. - u).powi(2), -23. * bounce);
        let origin = center - vec2(0., 15.);
        let accent = if c.modern { c.accent } else { hex(0x10dd87) };
        for i in 0..12 {
            let dir = Vec2::angled(i as f32 * std::f32::consts::TAU / 12.);
            let k = (t * 2. - 0.2).clamp(0., 1.);
            let r = if i % 2 == 0 { 4. } else { 2. };
            p.rect_filled(
                Rect::from_center_size(origin + dir * (24. + k * 53.), Vec2::splat(r)),
                0,
                accent.gamma_multiply(1. - k),
            );
        }
        let tex = self.intro_texture.get_or_insert_with(|| {
            ui.ctx().load_texture(
                "ExoFlow launch",
                pixels(Pose::default(), 0, &self.style),
                egui::TextureOptions::NEAREST,
            )
        });
        let image = Rect::from_center_size(origin + offset, Vec2::splat(74. + bounce * 6.));
        p.image(
            tex.id(),
            image,
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
            C::WHITE,
        );
        let baseline = center + vec2(0., 27.);
        p.hline(
            center.x - 38. * u..=center.x + 38. * u,
            baseline.y,
            Stroke::new(2., accent),
        );
        p.text(
            center + vec2(0., 48.),
            Align2::CENTER_CENTER,
            "ExoFlow",
            bold(21.),
            c.text.gamma_multiply(u),
        );
        ui.ctx().request_repaint_after(Duration::from_millis(33));
    }

    /// A dock of its own keeps the status visible while the transcript scrolls.
    pub(in super::super) fn dock(
        &mut self,
        ui: &Ui,
        c: Colors,
        area: Rect,
        label: Option<&str>,
        enabled: bool,
        paused: bool,
        started: Option<std::time::Instant>,
    ) -> (f32, bool) {
        let active = label.is_some();
        let row = if active { 42. } else { 0. };
        let width = (area.width() - 28.).max(0.);
        if area.height() < row + 32. || width < 130. {
            return (0., false);
        }
        let max = ((area.height() - row) * 0.34).min(width - 18.);
        let size = (self.style.size as f32 * 0.46).min(max);
        let visible = c.pet && size >= 21.;
        let bottom = area.bottom() - row;
        let left = area.left() + 14.;
        if visible {
            let range = width - size - 10.;
            let x = left + range * self.style.position;
            let mut r = Rect::from_min_size(pos2(x, bottom - size), Vec2::splat(size));
            let response = ui.interact(
                r,
                ui.make_persistent_id("docked companion"),
                Sense::click_and_drag(),
            );
            let (now, focused) = ui.input(|i| (i.time, i.focused));
            if response.dragged() {
                let prev = self.style.position;
                self.style.position = (prev + response.drag_delta().x / range).clamp(0., 1.);
                r = r.translate(vec2((self.style.position - prev) * range, 0.));
            }
            if response.drag_stopped() {
                self.persist();
            }
            let thinking = active && !paused && label != Some("Waiting for you");
            self.react(response, now, thinking);
            self.paint(ui, r, c, thinking, now, focused);
        }
        if enabled && !active {
            let h = if visible { size.max(30.) } else { 30. };
            let x = if visible {
                left + (width - size - 10.) * self.style.position
            } else {
                left
            };
            let at = if !visible {
                left
            } else if x + size + 118. <= area.right() {
                x + size + 6.
            } else {
                (x - 112.).max(left)
            };
            let badge = Rect::from_min_size(pos2(at, bottom - h / 2. - 14.), vec2(106., 28.));
            ui.painter().rect_filled(badge, 14, c.glass);
            ui.painter()
                .circle_filled(badge.left_center() + vec2(12., 0.), 3., c.accent);
            center_text(ui, left_pad(badge, 13.), "Thinking on", medium(13.), c.text);
            return (h + 10., false);
        }
        let mut toggle = false;
        if let Some(label) = label {
            let w = (width - 83.).min(420.);
            let pill = Rect::from_min_size(pos2(left, bottom), vec2(w, 38.));
            ui.painter().rect_filled(pill, 20, c.glass);
            let time = started.map_or(0, |v| v.elapsed().as_secs());
            let reserve = if w >= 134. { 62. } else { 8. };
            line(
                ui,
                Rect::from_min_max(pill.min + vec2(13., 0.), pill.max - vec2(reserve, 0.)),
                label,
                medium(14.),
                c.text,
            );
            if w >= 134. {
                let clock = format!("{}:{:02}", time / 60, time % 60);
                line(ui, left_pad(pill, w - 52.), &clock, font(13.), c.muted);
                if ui.is_enabled() && ui.input(|i| i.focused) {
                    ui.ctx().request_repaint_after(Duration::from_secs(1));
                }
            }
            let action = if paused { "Resume" } else { "Pause" };
            let btn = Rect::from_min_size(pill.right_top() + vec2(8., 0.), vec2(75., 38.));
            toggle = button(ui, btn, action, c.surface, c.border, 20).clicked();
            center_text(ui, btn, action, medium(14.), c.text);
        }
        (row + if visible { size + 10. } else { 0. }, toggle)
    }
}
