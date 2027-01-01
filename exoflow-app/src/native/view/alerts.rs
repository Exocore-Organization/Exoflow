//! Terminal notices are transient UI, separate from conversation messages.
use super::*;
mod settings_summary;
use settings_summary::Summary;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Alerts {
    last: Option<u64>,
    status: String,
    body: String,
    settings: Option<Summary>,
    error: bool,
    expanded: bool,
    until: Option<Instant>,
}

pub(super) fn narrative(state: &Value) -> bool {
    rows(state, "messages")
        .iter()
        .rev()
        .any(|m| !matches!(text(m, "role"), "info" | "error"))
}

impl Alerts {
    pub(super) fn observe(&mut self, state: &Value, switching: bool) {
        let latest = rows(state, "messages").last();
        let id = latest.and_then(|m| m["id"].as_u64());
        let status = text(state, "status");
        if switching {
            self.dismiss();
        } else if id != self.last
            && let Some(m) = latest
            && matches!(text(m, "role"), "info" | "error")
        {
            self.show(text(m, "text"), m["role"] == "error");
        } else if status != self.status
            && state["running"] != true
            && !self.expanded
            && self.until.is_none()
        {
            self.show(status, false);
        }
        self.last = id;
        if status != self.status {
            self.status = status.into();
        }
    }

    fn show(&mut self, s: &str, error: bool) {
        if s.trim().is_empty() {
            return;
        }
        self.settings = if error {
            None
        } else {
            Summary::parse(s.trim())
        };
        self.body = if self.settings.is_some() {
            "Settings overview".into()
        } else {
            s.trim().to_string()
        };
        self.error = error;
        self.expanded = self.settings.is_some();
        self.until = Some(
            Instant::now() + Duration::from_secs(if error || self.body.len() > 65 { 9 } else { 4 }),
        );
    }

    pub(super) fn dismiss(&mut self) -> bool {
        self.expanded = false;
        self.settings = None;
        self.body.clear();
        self.until.take().is_some()
    }

    pub(super) fn paint(&mut self, ui: &mut Ui, c: Colors, body: Rect, notice: &mut String) {
        if !notice.is_empty() {
            self.show(&std::mem::take(notice), false);
        }
        let Some(until) = self.until else { return };
        if !self.expanded {
            let delay = until.saturating_duration_since(Instant::now());
            if delay.is_zero() {
                self.dismiss();
                return;
            }
            ui.ctx().request_repaint_after(delay);
        }
        if body.height() < 48. {
            return;
        }
        let height = if self.expanded && self.settings.is_some() {
            (body.height() - 8.).min(460.)
        } else if self.expanded {
            (body.height() * 0.7).clamp(100., 400.).min(body.height())
        } else {
            46.
        };
        let r = Rect::from_center_size(
            body.center_bottom() - vec2(0., height * 0.5 + 2.),
            vec2((body.width() - 16.).min(540.), height),
        );
        let color = if self.error { c.error } else { c.accent };
        ui.painter().rect_filled(r, 16, c.surface);
        ui.painter().rect_stroke(
            r,
            16,
            Stroke::new(
                1.,
                if self.settings.is_some() {
                    c.border
                } else {
                    mix(c.surface, color, 0.55)
                },
            ),
            egui::StrokeKind::Inside,
        );
        let header = section(r, 0., 46.);
        let close = Rect::from_center_size(header.right_center() - vec2(24., 0.), Vec2::splat(38.));
        if icon_button(
            ui,
            close,
            "Dismiss",
            "\u{e5cd}",
            c.muted,
            c.glass,
            C::TRANSPARENT,
        )
        .clicked()
        {
            self.dismiss();
            return;
        }
        let mut hit = Rect::from_min_max(header.min, header.max - vec2(45., 0.));
        if self.expanded
            && hit.width() >= 240.
            && let Some(summary) = &mut self.settings
        {
            let action = Rect::from_center_size(hit.right_center() - vec2(44., 0.), vec2(84., 36.));
            summary.toggle_all(ui, c, action);
            hit.max.x = action.left();
        }
        let toggle = ui.interact(hit, ui.make_persistent_id("show-notice"), Sense::click());
        if toggle
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            self.expanded = !self.expanded;
            self.until = Some(Instant::now() + Duration::from_secs(4));
            ui.ctx().request_repaint();
        }
        icon(
            ui,
            Rect::from_center_size(hit.left_center() + vec2(21., 0.), Vec2::splat(24.)),
            if self.expanded {
                "\u{e5cf}"
            } else {
                "\u{e5ce}"
            },
            21.,
            color,
        );
        line(
            ui,
            left_pad(hit, 40.),
            if self.expanded {
                if self.error {
                    "Error"
                } else if self.settings.is_some() {
                    "Settings overview"
                } else {
                    "Details"
                }
            } else {
                self.body.lines().next().unwrap_or("")
            },
            medium(14.),
            if self.error { color } else { c.text },
        );
        if self.expanded && r.height() > 60. {
            let area = Rect::from_min_max(r.min + vec2(15., 46.), r.max - vec2(15., 10.));
            ScrollArea::vertical()
                .id_salt(("alert-detail", self.last))
                .auto_shrink([false, true])
                .show(&mut child(ui, area, "notice"), |ui| {
                    if let Some(summary) = &mut self.settings {
                        summary.paint(ui, c);
                    } else {
                        ui.add(egui::Label::new(&self.body).wrap().selectable(true));
                    }
                });
        }
    }
}

#[test]
fn alerts_ignore_replayed_notices_and_keep_new_errors_readable() {
    let mut a = Alerts::default();
    let mut s = json!({"messages":[{"id":5,"role":"info","text":"old"}]});
    a.observe(&s, true);
    assert!(!narrative(&s) && a.until.is_none());
    s["messages"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":6,"role":"error","text":"failed\nmore"}));
    a.observe(&s, false);
    assert!(a.error && a.body == "failed\nmore");
    assert!(a.dismiss());
    a.observe(&s, false);
    assert!(a.until.is_none());
}
