use super::*;
pub(super) type Palette = [[u8; 3]; 3];
pub(super) const THEMES: [(&str, Palette); 5] = [
    ("Meadow", [[239, 238, 211], [117, 149, 86], [255, 217, 84]]),
    ("Lagoon", [[213, 241, 232], [49, 126, 129], [255, 181, 89]]),
    ("Walnut", [[247, 221, 180], [159, 100, 70], [243, 201, 48]]),
    (
        "Orchid",
        [[239, 226, 249], [136, 104, 160], [238, 154, 187]],
    ),
    ("Slate", [[222, 228, 237], [87, 109, 132], [119, 225, 235]]),
];

pub(super) fn rgb(p: [u8; 3]) -> C {
    C::from_rgb(p[0], p[1], p[2])
}

fn orient(col: u8, row: u8, flipped: bool) -> u8 {
    if flipped {
        7 - col + 8 * row
    } else {
        col + 8 * (7 - row)
    }
}

impl Chess {
    pub(super) fn board(&mut self, ui: &mut Ui, size: f32, interactive: bool) {
        let pad = ((ui.available_width() - size) / 2.).max(0.);
        let (outer, _) = ui.allocate_exact_size(vec2(ui.available_width(), size), Sense::hover());
        let r = Rect::from_min_size(outer.min + vec2(pad, 0.), Vec2::splat(size));
        let cell = size / 8.;
        let p = ui.painter();
        let colors = self.data.palette.map(rgb);
        let click = ui.interact(
            r,
            ui.make_persistent_id("chess-board"),
            if interactive {
                Sense::click_and_drag()
            } else {
                Sense::hover()
            },
        );
        click.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, interactive, "Chess board")
        });
        let at = |pos: egui::Pos2| {
            let q = (pos - r.min) / cell;
            if q.x < 0. || q.y < 0. || q.x >= 8. || q.y >= 8. {
                return None;
            }
            Some(orient(q.x as u8, q.y as u8, self.flip))
        };
        let can_move =
            interactive && self.human() && self.result.is_none() && self.promotion.is_none();
        if can_move
            && click.drag_started()
            && let Some(sq) = ui.input(|i| i.pointer.press_origin()).and_then(at)
            && self
                .position
                .piece(sq)
                .is_some_and(|pc| pc.is_ascii_uppercase() == self.position.white())
        {
            self.selected = Some(sq);
        }
        let pointer = click.interact_pointer_pos();
        if can_move
            && (click.clicked() || click.drag_stopped())
            && let Some(sq) = pointer.and_then(at)
            && !(click.drag_stopped() && self.selected == Some(sq))
        {
            self.choose(sq);
            ui.ctx().request_repaint();
        }
        let dragging = can_move && click.dragged();
        let last = self.data.moves.last().map(|s| [square(s), square(&s[2..])]);
        let mut targets = [false; 64];
        if let Some(from) = self.selected {
            for mv in &self.legal {
                if square(mv) == from {
                    targets[square(&mv[2..]) as usize] = true;
                }
            }
        }
        let corner = (cell * 0.18).clamp(3., 13.) as u8;
        let mut held = None;
        for row in 0..8 {
            for file in 0..8 {
                let id = orient(file, row, self.flip);
                let idx = ((row + file) % 2) as usize;
                let start = r.min + vec2(file as f32, row as f32) * cell;
                let b = Rect::from_min_max(start, start + Vec2::splat(cell));
                let mut tone = colors[idx];
                if last.is_some_and(|pair| pair.contains(&id)) {
                    tone = mix(tone, colors[2], 0.58)
                }
                if self.selected == Some(id) {
                    tone = mix(tone, colors[2], 0.89);
                }
                let rounding = egui::CornerRadius {
                    nw: if row == 0 && file == 0 { corner } else { 0 },
                    ne: if row == 0 && file == 7 { corner } else { 0 },
                    sw: if row == 7 && file == 0 { corner } else { 0 },
                    se: if row == 7 && file == 7 { corner } else { 0 },
                };
                p.rect_filled(b, rounding, tone);
                let piece = self.position.piece(id);
                if self.checked && piece == Some(if self.position.white() { 'K' } else { 'k' }) {
                    p.circle_filled(b.center(), cell * 0.48, hex(0xf07c6e));
                }
                if targets[id as usize] {
                    let marker = C::from_black_alpha(85);
                    if piece.is_some() {
                        p.circle_stroke(b.center(), cell * 0.45, Stroke::new(cell * 0.08, marker));
                    } else {
                        p.circle_filled(b.center(), cell * 0.14, marker);
                    }
                }
                if self.data.coordinates && cell >= 27. {
                    let color =
                        if tone.r() as u16 * 3 + tone.g() as u16 * 6 + tone.b() as u16 > 1520 {
                            C::from_black_alpha(155)
                        } else {
                            C::from_white_alpha(225)
                        };
                    let f = medium((cell * 0.19).clamp(8., 14.));
                    if file == 0 {
                        p.text(
                            b.min + vec2(3., 1.),
                            Align2::LEFT_TOP,
                            (1 + id / 8).to_string(),
                            f.clone(),
                            color,
                        );
                    }
                    if row == 7 {
                        p.text(
                            b.max - vec2(3., 1.),
                            Align2::RIGHT_BOTTOM,
                            ((b'a' + id % 8) as char).to_string(),
                            f,
                            color,
                        );
                    }
                }
                if let Some(pc) = piece {
                    if dragging && self.selected == Some(id) {
                        held = Some(pc);
                    } else {
                        self.pieces.paint(ui, b.shrink(cell * 0.023), pc);
                    }
                }
            }
        }
        if let (Some(pc), Some(pos)) = (held, pointer) {
            self.pieces.paint(
                ui,
                Rect::from_center_size(pos, Vec2::splat(cell * 1.16)),
                pc,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn orientation_and_selection() {
        assert_eq!(orient(4, 6, false), 12);
        assert_eq!(orient(3, 1, true), 12);
        let mut g = Chess::default();
        g.sync();
        g.data.sound = false;
        g.choose(12);
        g.choose(36);
        assert!(g.data.moves.is_empty());
        g.choose(12);
        g.choose(28);
        assert_eq!(g.data.moves, ["e2e4"]);
        g.choose(52);
        g.choose(36);
        assert_eq!(g.data.moves.len(), 1);
        g.undo();
        assert!(g.data.moves.is_empty());
    }
}
