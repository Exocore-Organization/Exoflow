//! Local game library. The drawer always opens the same catalog, even offline.
use super::*;
use std::path::Path;

pub(super) const TITLE: &str = "Mini Games";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Game {
    Chess,
}

// Catalog order is independent of saved game state.
const GAMES: &[(Game, &str)] = &[(Game::Chess, "Chess")];

pub(super) fn open(view: &mut View) {
    view.games_back = view.page;
    view.page = Page::MiniGames;
}

pub(super) fn show(app: &mut Native, ui: &mut Ui, root: &Path, connected: bool) {
    if let Page::Game(game) = app.view.page {
        match game {
            Game::Chess => {
                app.view.chess.init(root);
                chess::show(app, ui, connected);
            }
        }
        return;
    }

    let c = app.view.colors(ui, app.state);
    c.apply(ui);
    let screen = ui.available_rect_before_wrap();
    ui.painter().rect_filled(screen, 0, c.base);
    if screen.width() < 140. || screen.height() < 80. {
        return;
    }
    let width = (screen.width() - 24.).min(1000.);
    let columns = (((width + 14.) / 304.).floor() as usize).clamp(1, GAMES.len());
    let width = width.min(424. * columns as f32);
    let frame = Rect::from_center_size(screen.center(), vec2(width, screen.height()));
    let bar = section(frame, 0., 60.);
    let back = Rect::from_center_size(bar.left_center() + vec2(21., 0.), Vec2::splat(42.));
    if icon_button(
        ui,
        back,
        "Back",
        "\u{e5c4}",
        c.text,
        c.glass,
        C::TRANSPARENT,
    )
    .clicked()
        || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        app.view.page = app.view.games_back;
        return;
    }
    center_text(ui, bar, TITLE, bold(18.), c.text);
    let body = Rect::from_min_max(bar.left_bottom(), frame.max);
    ScrollArea::vertical()
        .id_salt("games-catalog")
        .auto_shrink([false, false])
        .show(&mut child(ui, body, "library"), |ui| {
            ui.add_space(8.);
            ui.spacing_mut().item_spacing.y = 14.;
            let w = (ui.available_width() + 14.) / columns as f32 - 14.;
            let size = (body.height() - 128.).clamp(128., 200.).min(w - 28.);
            for row in GAMES.chunks(columns) {
                let (strip, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), size + 112.), Sense::hover());
                if !ui.is_rect_visible(strip) {
                    continue;
                }
                for (i, &(game, name)) in row.iter().enumerate() {
                    let r = Rect::from_min_size(
                        strip.min + vec2(i as f32 * (w + 14.), 0.),
                        vec2(w, strip.height()),
                    );
                    let hit = button(ui, r, name, c.surface, c.border, 22);
                    let cover = section(r.shrink(6.), 0., size + 26.);
                    ui.painter()
                        .rect_filled(cover, 17, mix(c.glass, c.accent, 0.04));
                    let art = Rect::from_center_size(cover.center(), Vec2::splat(size));
                    let mut preview = child(ui, art, name);
                    let (action, detail) = match game {
                        Game::Chess => {
                            app.view.chess.init(root);
                            app.view.chess.preview(&mut preview)
                        }
                    };
                    let footer = section(r, size + 32., 80.).shrink2(vec2(16., 0.));
                    let button_width = if action == "Continue" { 96. } else { 80. };
                    let mut label = footer;
                    if footer.width() >= 210. {
                        let play = Rect::from_center_size(
                            footer.right_center() - vec2(button_width / 2., 0.),
                            vec2(button_width, 42.),
                        );
                        ui.painter().rect_filled(play, 21, c.accent);
                        center_text(ui, play, action, medium(15.), c.on_accent);
                        label.max.x = play.left() - 8.;
                    }
                    line(ui, section(label, 14., 28.), name, bold(21.), c.text);
                    line(ui, section(label, 42., 24.), &detail, font(13.), c.muted);
                    if hit.clicked() {
                        match game {
                            Game::Chess => app.view.chess.enter(),
                        }
                        app.view.page = Page::Game(game);
                    }
                }
            }
            ui.add_space(12.);
        });
}
