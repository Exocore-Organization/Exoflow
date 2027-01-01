//! Release discovery is independent of the TUI and never uses provider credentials.
use super::*;
use exoflow_updater::{Controller, Offer, Status};
use std::{path::Path, time::Duration};

#[derive(Default)]
pub(super) struct Updates {
    controller: Option<Controller>,
    version: String,
    focused: bool,
}
impl Updates {
    pub(super) fn tick(&mut self, ui: &Ui, root: &Path) {
        let controller = self.controller.get_or_insert_with(|| {
            self.version = format!("v{}", env!("CARGO_PKG_VERSION"));
            let controller = Controller::for_app(root.into());
            #[cfg(target_os = "android")]
            {
                use crate::native_android::updates as apk;
                controller.android(apk::installed_apk(), apk::install_apk);
                if let Some(build) = apk::build_number() {
                    self.version.push_str(&format!(" ({build})"));
                }
            }
            controller
        });
        let focused = ui.input(|i| i.focused);
        if focused && !self.focused && controller.automatic() {
            controller.resume();
        }
        self.focused = focused;
        controller.poll_automatic();
        if controller.installed() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if controller.snapshot().busy {
            ui.ctx().request_repaint_after(Duration::from_millis(200));
        }
        if controller.automatic() {
            ui.ctx().request_repaint_after(Duration::from_secs(60));
        }
    }

    pub(super) fn alert(&self, ui: &Ui, c: Colors) {
        let Some(controller) = &self.controller else {
            return;
        };
        let status = controller.snapshot();
        let Some(offer) = &status.offer else { return };
        let screen = ui.ctx().content_rect();
        egui::Modal::new(egui::Id::unique("official-update"))
            .frame(Frame::NONE)
            .show(ui.ctx(), |ui| {
                ui.set_width((screen.width() - 32.).clamp(100., 410.));
                c.apply(ui);
                ScrollArea::vertical()
                    .max_height((screen.height() - 32.).max(80.))
                    .show(ui, |ui| {
                        offer_panel(ui, c, controller, &status, offer);
                    });
            });
    }
}

fn size(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1 << 20 {
        format!("{:.1} KiB", n as f64 / 1024.)
    } else {
        format!("{:.1} MiB", n as f64 / 1048576.)
    }
}

fn savings(offer: &Offer) -> String {
    if offer.delta {
        format!(
            "Delta patch · {}\nSave {} compared with the full package",
            size(offer.download),
            size(offer.full.saturating_sub(offer.download))
        )
    } else {
        format!("Full package · {}", size(offer.full))
    }
}

fn panel(ui: &mut Ui, c: Colors, f: impl FnOnce(&mut Ui)) {
    Frame::new()
        .corner_radius(21)
        .fill(c.surface)
        .stroke(Stroke::new(1., mix(c.surface, c.text, 0.11)))
        .inner_margin(13)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.;
            f(ui);
        });
    ui.add_space(10.);
}

fn settings_row(ui: &mut Ui, c: Colors, title: &str, detail: &str, on: bool) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.), Sense::hover());
    let clicked = button(ui, r, title, C::TRANSPARENT, C::TRANSPARENT, 13).clicked();
    let bounds = Rect::from_min_max(r.min + vec2(4., 0.), r.max - vec2(60., 0.));
    line(ui, section(bounds, 7., 24.), title, medium(15.), c.text);
    line(ui, section(bounds, 32., 19.), detail, font(13.), c.muted);
    settings::switch(ui, r, c, on);
    clicked
}

fn action(ui: &mut Ui, c: Colors, label: &str, primary: bool) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
    let clicked = button(
        ui,
        r,
        label,
        if primary { c.accent } else { c.glass },
        C::TRANSPARENT,
        16,
    )
    .clicked();
    center_text(
        ui,
        r,
        label,
        medium(14.),
        if primary { c.on_accent } else { c.text },
    );
    clicked
}

fn offer_panel(ui: &mut Ui, c: Colors, controller: &Controller, status: &Status, offer: &Offer) {
    panel(ui, c, |ui| {
        ui.label(
            RichText::new("Official update")
                .font(medium(14.))
                .color(c.accent),
        );
        ui.label(
            RichText::new(format!("v{}  →  v{}", offer.installed, offer.available))
                .font(bold(19.))
                .color(c.text),
        );
        if status.ready.is_none() {
            ui.label(RichText::new(savings(offer)).font(font(14.)).color(c.muted));
        } else {
            ui.label(
                RichText::new("Package verified")
                    .font(medium(14.))
                    .color(c.accent),
            );
        }
        if !offer.notes.is_empty() {
            ui.collapsing("Release notes", |ui| {
                ui.label(&offer.notes);
            });
        }
        if !status.message.starts_with("Official update v")
            && !status.message.starts_with("Ready to install v")
        {
            ui.label(&status.message);
        }
        if status.busy {
            if status.total > 0 {
                ui.add(
                    egui::ProgressBar::new(status.done as f32 / status.total as f32)
                        .show_percentage(),
                );
            }
            if status.message != "Opening installer…" && action(ui, c, "Cancel", false) {
                controller.command("cancel");
            }
            return;
        }
        ui.add_space(8.);
        ui.label(
            RichText::new("Save your work first. Reopen ExoFlow after installation.")
                .font(font(13.))
                .color(c.muted),
        );
        let label = if status.ready.is_some() {
            "Install verified update".to_owned()
        } else if offer.delta {
            format!("Update with patch · {}", size(offer.download))
        } else {
            format!("Update · {}", size(offer.download))
        };
        if action(ui, c, &label, true) {
            controller.apply_offer(offer);
        }
        if status.ready.is_none() {
            if offer.delta
                && action(
                    ui,
                    c,
                    &format!("Full package · {}", size(offer.full)),
                    false,
                )
            {
                controller.command("full");
            }
        }
        if action(ui, c, "Later", false) {
            controller.command("later");
        }
    });
}

pub(super) fn show(app: &mut Native<'_>, ui: &mut Ui, c: Colors) {
    let updates = &app.view.updates;
    let Some(controller) = &updates.controller else {
        return;
    };
    let status = controller.snapshot();
    ui.add_space(14.);
    panel(ui, c, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.), Sense::hover());
        let mark = Rect::from_center_size(r.left_center() + vec2(24., 0.), Vec2::splat(42.));
        ui.painter()
            .circle_filled(mark.center(), 21., mix(c.surface, c.accent, 0.14));
        icon(ui, mark, "\u{e923}", 23., c.accent);
        line(
            ui,
            left_pad(section(r, 5., 25.), 58.),
            "ExoFlow Agent",
            bold(18.),
            c.text,
        );
        line(
            ui,
            left_pad(section(r, 31., 20.), 58.),
            &updates.version,
            font(14.),
            c.muted,
        );
        if status.busy {
            ui.ctx().request_repaint_after(Duration::from_millis(160));
            if status.total > 0 {
                let fraction = (status.done as f32 / status.total as f32).min(1.);
                ui.add(
                    egui::ProgressBar::new(fraction)
                        .fill(c.accent)
                        .show_percentage(),
                );
                ui.label(format!("{} / {}", size(status.done), size(status.total)));
            }
            if action(ui, c, "Cancel", false) {
                controller.command("cancel");
            }
        } else if action(ui, c, "Check for updates", true) {
            controller.command("check");
        }
        if !status.message.starts_with("Official update v")
            && !status.message.starts_with("Ready to install v")
            && status.message != format!("ExoFlow v{}", env!("CARGO_PKG_VERSION"))
        {
            ui.add_space(4.);
            ui.label(
                RichText::new(&status.message)
                    .font(font(14.))
                    .color(c.muted),
            );
        }
        ui.add_enabled_ui(!status.busy, |ui| {
            if settings_row(
                ui,
                c,
                "Check automatically",
                "At launch and daily while open",
                status.automatic,
            ) {
                controller.command(if status.automatic {
                    "disable-auto"
                } else {
                    "enable-auto"
                });
            }
            if settings_row(
                ui,
                c,
                "Beta releases",
                if status.beta {
                    "Include pre-releases"
                } else {
                    "Stable releases only"
                },
                status.beta,
            ) {
                controller.command(if status.beta { "stable" } else { "beta" });
            }
        });
    });
    if let Some(offer) = status.offer.as_ref() {
        offer_panel(ui, c, controller, &status, offer);
    }
    panel(ui, c, |ui| {
        ui.label(
            RichText::new("Delta updates")
                .font(medium(16.))
                .color(c.text),
        );
        let label = if option_env!("EXOFLOW_RELEASE_PUBLIC_KEY").is_some() {
            "Automatic · When your installed version matches, ExoFlow offers the smaller patch first. Review the download size before updating."
        } else {
            "This build can check release versions. Downloads need a build with the official release verification key."
        };
        ui.label(RichText::new(label).font(font(14.)).color(c.muted));
    });
    panel(ui, c, |ui| {
        ui.label(
            RichText::new("Exocore Organization")
                .font(medium(16.))
                .color(c.text),
        );
        ui.label(
            RichText::new(exoflow_updater::manifest::REPOSITORY)
                .font(font(13.))
                .color(c.muted),
        );
        ui.add_space(6.);
        for (label, body) in [
            ("ExoFlow license", include_str!("../../../../LICENSE")),
            (
                "Roboto license",
                include_str!("../../../assets/fonts/Roboto.LICENSE"),
            ),
            (
                "Material icons license",
                include_str!("../../../assets/fonts/Material.LICENSE"),
            ),
        ] {
            ui.collapsing(label, |ui| {
                ui.label(RichText::new(body).font(font(13.)).color(c.muted));
            });
        }
    });
    if ui.ctx().input(|i| i.pointer.any_released()) {
        ui.ctx().request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_offer_distinguishes_patch_and_full_package() {
        let mut offer = Offer {
            installed: "0.1.0".into(),
            package_hash: String::new(),
            available: "0.2.0".into(),
            notes: String::new(),
            download: 1024,
            full: 1049600,
            delta: true,
        };
        assert!(savings(&offer).contains("Save 1.0 MiB"));
        offer.delta = false;
        assert_eq!(savings(&offer), "Full package · 1.0 MiB");
    }
}
