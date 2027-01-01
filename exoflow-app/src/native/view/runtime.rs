use super::*;

/// Keep runtime controls scrollable even when Android reserves the lower
/// portion of the window for its keyboard.
fn page(
    view: &mut View,
    ui: &mut Ui,
    client: &mut Client,
    title: &str,
    content: impl FnOnce(&mut View, &mut Ui, &mut Client, Colors),
) {
    let c = view.colors(ui, &client.state);
    c.apply(ui);
    let screen = ui.available_rect_before_wrap();
    ui.painter().rect_filled(screen, 0, c.base);
    let home = Rect::from_center_size(
        screen.center(),
        vec2((screen.width() - 32.).clamp(20., 420.), screen.height()),
    );
    let mut column = child(ui, home, "runtime");
    ScrollArea::vertical()
        .id_salt(title)
        .auto_shrink([false, false])
        .show(&mut column, |ui| {
            let short = home.height() < 500.;
            ui.add_space(if client.connected && view.page == Page::Runtime {
                14.
            } else {
                ((home.height() - 450.) * 0.34).clamp(6., 154.)
            });
            ui.vertical_centered(|ui| {
                if c.pet && !short && view.page != Page::Runtime {
                    let (pet, _) = ui.allocate_exact_size(Vec2::splat(84.), Sense::hover());
                    view.pet.show(ui, pet, c, false);
                    ui.add_space(4.);
                }
                ui.label(RichText::new(title).font(bold(if short { 21. } else { 25. })));
            });
            ui.add_space(if short { 2. } else { 12. });
            content(view, ui, client, c);
            ui.add_space(16.);
        });
}

fn panel(c: Colors) -> Frame {
    Frame::new()
        .fill(c.surface)
        .corner_radius(if c.modern { 16 } else { 24 })
        .stroke(Stroke::new(
            1.,
            if c.modern {
                mix(c.surface, c.accent, 0.28)
            } else {
                c.border
            },
        ))
        .inner_margin(16)
}

fn primary(ui: &mut Ui, c: Colors, enabled: bool, label: &str) -> bool {
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(label).font(medium(15.)).color(c.on_accent))
            .fill(c.accent)
            .corner_radius(if c.modern { 16 } else { 24 })
            .min_size(vec2(ui.available_width(), 46.))
            .wrap(),
    )
    .clicked()
}

fn secondary(ui: &mut Ui, c: Colors, label: &str, color: C) -> bool {
    ui.add(
        egui::Button::new(RichText::new(label).font(medium(14.)).color(color))
            .fill(c.base)
            .stroke(Stroke::new(1., c.border))
            .corner_radius(if c.modern { 14 } else { 23 })
            .min_size(vec2(ui.available_width(), 44.))
            .wrap(),
    )
    .clicked()
}

pub(super) fn onboard(view: &mut View, ui: &mut Ui, client: &mut Client) {
    page(
        view,
        ui,
        client,
        "Welcome to ExoFlow",
        |view, ui, client, c| {
            panel(c).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("What should I call you?").font(medium(17.)));
                ui.label(
                    RichText::new("This name appears in your greeting.")
                        .color(c.muted)
                        .font(font(14.)),
                );
                ui.add_space(3.);
                let field = ui.add(
                    TextEdit::singleline(&mut view.username)
                        .hint_text("Your name")
                        .font(font(16.))
                        .frame(Frame::new().fill(c.base).corner_radius(14).inner_margin(12))
                        .desired_width(ui.available_width())
                        .char_limit(64),
                );
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if !field.has_focus() && !field.lost_focus() && ui.memory(|m| m.focused().is_none())
                {
                    field.request_focus();
                }
                let name = view.username.trim();
                let ready = !client.busy && !name.is_empty();
                if primary(ui, c, ready, "Continue") || (ready && enter) {
                    client.send(json!({"op":"username","text":name}));
                }
                if !text(&client.state, "status").is_empty() {
                    ui.label(RichText::new(text(&client.state, "status")).color(c.muted));
                }
            });
            if secondary(ui, c, "Runtime & connections", c.text) {
                view.page = Page::Runtime;
            }
        },
    );
}

fn status(ui: &mut Ui, c: Colors, client: &Client) {
    let android = cfg!(target_os = "android");
    let host = if android {
        "Ubuntu on this phone"
    } else {
        "This computer"
    };
    let active = client.connected;
    panel(c).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
        let avatar = Rect::from_center_size(r.left_center() + vec2(22., 0.), Vec2::splat(44.));
        ui.painter()
            .rect_filled(avatar, 15, mix(c.surface, c.accent, 0.12));
        icon(
            ui,
            avatar,
            if android { "\u{e32c}" } else { "\u{e30a}" },
            23.,
            c.text,
        );
        let label = left_pad(r, 56.);
        line(ui, section(label, 1., 22.), host, medium(16.), c.text);
        line(
            ui,
            section(label, 24., 20.),
            "Local runtime",
            font(13.),
            c.muted,
        );
        ui.add_space(1.);
        ui.painter()
            .hline(r.x_range(), ui.cursor().top(), Stroke::new(1., c.border));
        ui.add_space(4.);
        ui.horizontal_top(|ui| {
            let (dot, _) = ui.allocate_exact_size(vec2(14., 18.), Sense::hover());
            let color = if active { c.accent } else { c.muted };
            if client.busy && !active {
                ui.put(dot, egui::Spinner::new().size(13.).color(color));
            } else {
                ui.painter().circle_filled(dot.center(), 4., color);
            }
            ui.add(egui::Label::new(RichText::new(&client.status).font(font(14.))).wrap());
        });
        #[cfg(target_os = "android")]
        if !active {
            let android = crate::native_android::status();
            if !android.is_empty() && android != client.status {
                ui.label(RichText::new(android).font(font(13.)).color(c.muted));
            }
        }
        if !active && !client.busy && !android {
            ui.label(
                RichText::new(
                    "Start the local TUI or reconnect to one already running on this computer.",
                )
                .font(font(14.))
                .color(c.muted),
            );
        }
    });
}

fn autostart(ui: &mut Ui, client: &mut Client, c: Colors) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
    let label = "Start when ExoFlow opens";
    let response = button(ui, r, label, C::TRANSPARENT, C::TRANSPARENT, 14);
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::CheckBox,
            ui.is_enabled(),
            client.auto_start,
            label,
        )
    });
    if response.clicked() {
        client.set_auto_start(!client.auto_start);
    }
    let mut title = r;
    title.min.x += 5.;
    title.max.x -= 62.;
    line(ui, title, label, font(14.), c.text);
    settings::switch(ui, r, c, client.auto_start);
}

#[cfg(target_os = "android")]
fn setup(view: &mut View, ui: &mut Ui, client: &mut Client, c: Colors) {
    panel(c).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new("Ubuntu and ExoFlow TUI").font(medium(16.)));
        ui.label(RichText::new("The app verifies the bundled Ubuntu image, installs exoflow-tui in ~/.local/bin and connects on localhost. No separate download is needed.").font(font(14.)).color(c.muted));
    });
    if client.busy {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(400));
        if secondary(ui, c, "Cancel setup", c.error) {
            client.stop();
        }
    } else {
        if primary(ui, c, true, "Install Ubuntu and start") {
            view.page = Page::Chat;
            client.start(true);
        }
        if secondary(ui, c, "Android app settings", c.text)
            && !crate::native_android::open_app_settings()
        {
            client.status = "Open Android settings → Apps → ExoFlow Agent.".into();
        }
    }
}

pub(super) fn show(view: &mut View, ui: &mut Ui, client: &mut Client) {
    let title = if client.connected {
        "Local engine"
    } else {
        "Connect to ExoFlow"
    };
    page(view, ui, client, title, |view, ui, client, c| {
        status(ui, c, client);
        if client.connected {
            background(ui, c, client);
        }
        autostart(ui, client, c);
        if client.connected {
            if primary(
                ui,
                c,
                true,
                if view.from_settings {
                    "Back to settings"
                } else {
                    "Back to chat"
                },
            ) || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                view.page = if std::mem::take(&mut view.from_settings) {
                    Page::Settings
                } else {
                    Page::Chat
                };
            }
            if secondary(ui, c, "Stop engine", c.error) {
                view.page = Page::Chat;
                client.stop();
            }
            ui.label(
                RichText::new("Stopping also turns off automatic startup.")
                    .font(font(13.))
                    .color(c.muted),
            );
        } else {
            #[cfg(target_os = "android")]
            if !crate::native_android::installed() {
                setup(view, ui, client, c);
                if secondary(ui, c, games::TITLE, c.text) {
                    games::open(view);
                }
                return;
            }
            if primary(
                ui,
                c,
                !client.busy,
                if client.busy {
                    "Connecting…"
                } else {
                    "Start runtime"
                },
            ) {
                view.page = Page::Chat;
                client.start(false);
            }
            if secondary(ui, c, games::TITLE, c.text) {
                games::open(view);
            }
            if client.busy && secondary(ui, c, "Stop", c.error) {
                client.stop();
            }
            #[cfg(target_os = "android")]
            if !client.busy && secondary(ui, c, "Repair Ubuntu · keep workspace", c.text) {
                view.page = Page::Chat;
                client.start(true);
            }
        }
        ui.collapsing(RichText::new("Connection details").font(medium(14.)).color(c.muted),|ui|{
            let seconds=client.connected_at.map(|t|t.elapsed().as_secs()).unwrap_or_default();
            ui.label(format!("ExoFlow {}  ·  {}  ·  {}",env!("CARGO_PKG_VERSION"),std::env::consts::OS,std::env::consts::ARCH));
            if client.connected{
                ui.label(format!("Connected for {}m {:02}s  ·  {} interruptions",seconds/60,seconds%60,client.reconnects));
                ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
            }
            ui.label("The local TUI handles all model and tool requests. Allow Remote connects the app to this runtime on localhost.");
            ui.add(egui::Label::new(RichText::new("exoflow-tui --allow-remote").font(FontId::monospace(14.))).wrap().selectable(true));
        });
    });
}

#[cfg(target_os = "android")]
fn background(ui: &mut Ui, c: Colors, client: &mut Client) {
    panel(c).show(ui,|ui|{
        ui.set_width(ui.available_width());
        ui.label(RichText::new("Background running").font(medium(15.)));
        ui.label(RichText::new(crate::native_android::status()).font(font(13.)).color(c.muted));
        ui.label(RichText::new("Close the window to leave Ubuntu running. Use Stop engine in the notification to end the session. Android may still stop the service.").font(font(13.)).color(c.muted));
        if secondary(ui,c,"Android app settings",c.text) && !crate::native_android::open_app_settings() {
            client.status="Open Android settings → Apps → ExoFlow Agent.".into();
        }
    });
}
#[cfg(not(target_os = "android"))]
fn background(ui: &mut Ui, c: Colors, client: &mut Client) {
    panel(c).show(ui,|ui|{
        ui.set_width(ui.available_width());
        let (r,_) = ui.allocate_exact_size(vec2(ui.available_width(),44.),Sense::hover());
        let label="Keep engine running on close";
        if button(ui,r,label,C::TRANSPARENT,C::TRANSPARENT,14).clicked(){
            let on=!client.keep_alive;
            if std::fs::write(client.root.join("keep-runtime"),if on{b"1"}else{b"0"}).is_ok(){
                client.keep_alive=on;
            }else{client.status="Could not save background setting.".into();}
        }
        settings::switch(ui,r,c,client.keep_alive);
        line(ui,Rect::from_min_max(r.min,r.max-vec2(64.,0.)),label,medium(14.),c.text);
        let desc=if client.keep_alive{"Reopen ExoFlow to reconnect or stop the engine. Active permissions remain in effect."}else{"Idle engines started by this window stop on close. Active jobs and independently started engines stay running."};
        ui.label(RichText::new(desc).font(font(13.)).color(c.muted));
    });
}
