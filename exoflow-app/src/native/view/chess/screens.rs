use super::*;

fn strip(ui: &mut Ui, height: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover())
        .0
}
fn action(ui: &Ui, r: Rect, label: &str, active: bool, c: Colors) -> bool {
    let b = button(
        ui,
        r,
        label,
        if active { c.accent } else { c.glass },
        C::TRANSPARENT,
        14,
    );
    center_text(
        ui,
        r,
        label,
        medium(14.),
        if active { c.on_accent } else { c.text },
    );
    b.clicked()
}
fn title(ui: &mut Ui, label: &str, c: Colors) {
    let r = strip(ui, 22.);
    line(ui, left_pad(r, 3.), label, medium(14.), c.muted);
}

impl Chess {
    pub(super) fn show(&mut self, app: &mut Native, ui: &mut Ui, c: Colors, connected: bool) {
        let screen = ui.available_rect_before_wrap();
        ui.painter().rect_filled(screen, 0, c.base);
        if screen.width() < 120. || screen.height() < 80. {
            return;
        }
        let width = (screen.width() - 20.).min(640.);
        let frame = Rect::from_center_size(screen.center(), vec2(width, screen.height()));
        let bar = section(frame, 0., 56.);
        let back = Rect::from_center_size(bar.left_center() + vec2(21., 0.), Vec2::splat(40.));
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
            self.back(app);
            return;
        }
        let heading = match self.panel {
            Screen::Board => "Chess",
            Screen::Setup => "New game",
            Screen::Games => "History",
            Screen::Design => "Board style",
            Screen::Pets => "Change pet",
            Screen::Resign => "Resign",
        };
        center_text(ui, bar, heading, bold(18.), c.text);
        if self.panel == Screen::Board {
            let sound =
                Rect::from_center_size(bar.right_center() - vec2(21., 0.), Vec2::splat(40.));
            if icon_button(
                ui,
                sound,
                if self.data.sound {
                    "Mute moves"
                } else {
                    "Enable sounds"
                },
                if self.data.sound {
                    "\u{e050}"
                } else {
                    "\u{e04f}"
                },
                c.text,
                c.glass,
                C::TRANSPARENT,
            )
            .clicked()
            {
                self.data.sound = !self.data.sound;
                if self.data.sound {
                    sound::play(false);
                }
                self.autosave();
            }
            if icon_button(
                ui,
                sound.translate(vec2(-45., 0.)),
                "Flip board",
                "\u{e8d5}",
                c.text,
                c.glass,
                C::TRANSPARENT,
            )
            .clicked()
            {
                self.flip = !self.flip;
            }
            self.tick(ui, app, connected);
        }
        let body = Rect::from_min_max(bar.left_bottom(), frame.max);
        let mut content = child(ui, body, "chess");
        ScrollArea::vertical()
            .id_salt(heading)
            .auto_shrink([false, false])
            .show(&mut content, |ui| {
                ui.spacing_mut().item_spacing.y = 8.;
                if !self.warning.is_empty() {
                    ui.colored_label(c.error, &self.warning);
                }
                match self.panel {
                    Screen::Board => self.play_screen(app, ui, c, body.height()),
                    Screen::Setup => self.setup(app, ui, c, connected),
                    Screen::Games => self.games(app, ui, c),
                    Screen::Design => self.design(ui, c),
                    Screen::Pets => fox::settings(app, ui, c),
                    Screen::Resign => {
                        ui.label("End this game by resignation?");
                        let r = strip(ui, 46.);
                        if action(ui, r, "Resign", true, c) {
                            self.cancel(app);
                            self.redo.clear();
                            self.data.resigned = true;
                            self.sync();
                            self.autosave();
                            self.panel = Screen::Board;
                        }
                        let r = strip(ui, 46.);
                        if action(ui, r, "Keep playing", false, c) {
                            self.panel = Screen::Board;
                        }
                    }
                }
                ui.add_space(8.);
            });
    }
    fn player_label(&self, view: &View, c: Colors) -> String {
        match &self.data.opponent {
            Opponent::Pet => format!(
                "{}  ·  {}",
                if c.pet { fox::name(view) } else { "Offline" },
                LEVELS[self.data.level as usize - 1]
            ),
            Opponent::Local => "Two players".into(),
            Opponent::Model(id) => display_name(id),
        }
    }
    fn play_screen(&mut self, app: &mut Native, ui: &mut Ui, c: Colors, height: f32) {
        let header = strip(ui, 66.);
        let portrait =
            Rect::from_center_size(header.left_center() + vec2(32., 0.), Vec2::splat(62.));
        let pet = Rect::from_center_size(header.right_center() - vec2(23., 0.), Vec2::splat(42.));
        if icon_button(ui, pet, "Change pet", "\u{e91d}", c.text, c.glass, c.border).clicked() {
            self.panel = Screen::Pets;
        }
        if c.pet {
            app.view.pet.show(ui, portrait, c, self.job.is_some());
        } else {
            self.pieces.paint(
                ui,
                portrait.shrink(6.),
                if self.data.side { 'k' } else { 'K' },
            );
        }
        let box_rect = Rect::from_min_max(header.min + vec2(72., 4.), header.max - vec2(51., 4.));
        line(
            ui,
            section(box_rect, 3., 25.),
            &self.player_label(app.view, c),
            bold(16.),
            c.text,
        );
        let status = if let Some(end) = &self.result {
            end
        } else if self.promotion.is_some() {
            "Choose a promotion"
        } else if self.paused {
            "Opponent paused"
        } else if self.job.is_some() {
            "Thinking…"
        } else if self.checked {
            "Check!"
        } else if self.data.opponent == Opponent::Local {
            if self.position.white() {
                "White to move"
            } else {
                "Black to move"
            }
        } else if self.selected.is_some() {
            "Choose a destination"
        } else {
            "Your move"
        };
        line(
            ui,
            section(box_rect, 28., 24.),
            status,
            medium(14.),
            if self.checked { c.error } else { c.muted },
        );
        let size = ui
            .available_width()
            .min((height - 239.).max(260.))
            .min(610.)
            .floor();
        self.board(ui, size, true);
        if let Some(prefix) = self.promotion.clone() {
            ui.horizontal(|ui| {
                let w = ((ui.available_width() - 32.) / 5.).min(60.);
                for p in ['q', 'r', 'b', 'n'] {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(w), Sense::hover());
                    let mv = format!("{prefix}{p}");
                    if button(ui, r, &mv, c.glass, c.accent, 12).clicked() {
                        self.play(&mv);
                    }
                    self.pieces.paint(
                        ui,
                        r.shrink(3.),
                        if prefix.as_bytes()[3] == b'8' {
                            p.to_ascii_uppercase()
                        } else {
                            p
                        },
                    );
                }
                if ui.button("×").clicked() {
                    self.promotion = None;
                }
            });
        }
        let footer = strip(ui, 30.);
        let info = if !self.notice.is_empty() {
            self.notice.clone()
        } else if self.data.opponent == Opponent::Local {
            "Pass and play".into()
        } else {
            format!(
                "{}  ·  {}",
                match text(app.state, "username") {
                    "" => "You",
                    name => name,
                },
                if self.data.side { "White" } else { "Black" }
            )
        };
        let mut who = footer;
        who.max.x -= 80.;
        line(ui, left_pad(who, 5.), &info, medium(14.), c.text);
        let resign = Rect::from_min_size(footer.right_top() - vec2(74., 0.), vec2(74., 30.));
        if self.result.is_none() {
            if button(ui, resign, "Resign", c.glass, c.border, 10).clicked() {
                self.panel = Screen::Resign;
            }
            center_text(ui, resign, "Resign", medium(13.), c.error);
        }
        if self.paused && self.result.is_none() {
            let r = strip(ui, 40.);
            if action(
                ui,
                section(
                    Rect::from_min_max(r.min, r.center_bottom() - vec2(3., 0.)),
                    0.,
                    40.,
                ),
                "Resume",
                true,
                c,
            ) {
                self.paused = false;
                self.notice.clear();
            }
            if action(
                ui,
                Rect::from_min_max(r.center_top() + vec2(3., 0.), r.max),
                "Play offline",
                false,
                c,
            ) {
                self.data.opponent = Opponent::Pet;
                self.paused = false;
                self.notice.clear();
                self.autosave();
            }
        }
        let track = strip(ui, 32.);
        if self.notation.is_empty() {
            line(
                ui,
                left_pad(track, 5.),
                "Tap or drag a piece to begin",
                font(13.),
                c.muted,
            );
        } else {
            ScrollArea::horizontal()
                .id_salt(("moves", self.notation.len()))
                .stick_to_right(true)
                .auto_shrink([false, false])
                .show(&mut child(ui, track, "moves"), |ui| {
                    ui.horizontal(|ui| {
                        for (index, san) in self
                            .notation
                            .iter()
                            .enumerate()
                            .skip(self.notation.len().saturating_sub(60))
                        {
                            if index % 2 == 0 {
                                ui.label(
                                    RichText::new(format!("{}.", index / 2 + 1))
                                        .color(c.muted)
                                        .font(font(13.)),
                                );
                            }
                            ui.label(RichText::new(san).font(medium(14.)).color(
                                if index + 1 == self.notation.len() {
                                    c.accent
                                } else {
                                    c.text
                                },
                            ));
                        }
                    });
                });
        }
        let row = strip(ui, 60.);
        let width = (row.width() - 25.) / 6.;
        let actions = [
            ("Undo", "\u{e166}"),
            ("Redo", "\u{e15a}"),
            ("Board", "\u{e40a}"),
            ("Save", "\u{e161}"),
            ("History", "\u{e889}"),
            ("New", "\u{e145}"),
        ];
        for (i, (label, glyph)) in actions.iter().enumerate() {
            let r = Rect::from_min_size(
                row.min + vec2((width + 5.) * i as f32, 0.),
                vec2(width, 60.),
            );
            let enabled = if i == 1 {
                !self.redo.is_empty()
            } else {
                i != 0
                    || self.data.resigned
                    || self.data.moves.len()
                        > usize::from(!self.data.side && self.data.opponent != Opponent::Local)
            };
            let fg = if !enabled {
                c.muted.gamma_multiply(0.5)
            } else if i == 5 {
                c.on_accent
            } else {
                c.text
            };
            let fill = if i == 5 { c.accent } else { c.glass };
            if enabled && button(ui, r, label, fill, C::TRANSPARENT, 14).clicked() {
                match i {
                    0 => {
                        self.cancel(app);
                        self.undo();
                    }
                    1 => {
                        self.cancel(app);
                        self.redo();
                    }
                    2 => self.panel = Screen::Design,
                    3 => {
                        self.save();
                    }
                    4 => self.history(),
                    _ => {
                        self.next = self.data.clone();
                        self.next.moves.clear();
                        self.next.resigned = false;
                        self.random_side = false;
                        self.panel = Screen::Setup;
                    }
                }
            }
            if !enabled {
                ui.painter().rect_filled(r, 14, fill);
            }
            icon(ui, section(r, 6., 25.), glyph, 21., fg);
            center_text(
                ui,
                section(r, 32., 20.),
                label,
                medium(if width < 62. { 11. } else { 12. }),
                fg,
            );
        }
    }

    fn setup(&mut self, app: &mut Native, ui: &mut Ui, c: Colors, connected: bool) {
        title(ui, "Opponent", c);
        let active = match &self.next.opponent {
            Opponent::Pet => 0,
            Opponent::Local => 1,
            Opponent::Model(_) => 2,
        };
        if let Some(i) = settings::segments(ui, c, &["Offline", "Two players", "AI model"], active)
        {
            self.next.opponent = match i {
                0 => Opponent::Pet,
                1 => Opponent::Local,
                _ => Opponent::Model(text(app.state, "model").to_string()),
            };
        }
        let mut ready = true;
        match &mut self.next.opponent {
            Opponent::Pet => {
                title(ui, "Difficulty", c);
                for (i, desc) in [
                    "Learn the pieces",
                    "Relaxed play",
                    "Looks for tactics",
                    "Plans ahead",
                    "Deepest local search",
                ]
                .iter()
                .enumerate()
                {
                    let on = i + 1 == self.next.level as usize;
                    let r = strip(ui, 52.);
                    if button(
                        ui,
                        r,
                        LEVELS[i],
                        if on {
                            mix(c.glass, c.accent, 0.14)
                        } else {
                            c.surface
                        },
                        if on { c.accent } else { C::TRANSPARENT },
                        12,
                    )
                    .clicked()
                    {
                        self.next.level = (i + 1) as u8;
                    }
                    line(
                        ui,
                        left_pad(section(r, 5., 23.), 15.),
                        LEVELS[i],
                        medium(15.),
                        c.text,
                    );
                    line(
                        ui,
                        left_pad(section(r, 26., 18.), 15.),
                        desc,
                        font(13.),
                        c.muted,
                    );
                    if on {
                        icon(
                            ui,
                            Rect::from_center_size(
                                r.right_center() - vec2(22., 0.),
                                Vec2::splat(22.),
                            ),
                            "\u{e5ca}",
                            20.,
                            c.accent,
                        );
                    }
                }
            }
            Opponent::Model(selected) => {
                title(ui, "Model", c);
                ready = false;
                if connected && app.state.get("chess").is_some() {
                    for model in rows(app.state, "models") {
                        let id = text(model, "id");
                        if id.is_empty() {
                            continue;
                        }
                        let name = display_name(match text(model, "label") {
                            "" => id,
                            v => v,
                        });
                        if panels::row(ui, c, &name, "\u{e65f}", selected == id) {
                            *selected = id.into();
                        }
                        ready |= selected == id;
                    }
                    ui.label(RichText::new("Each turn sends the position and legal moves to the chosen provider. Usage may be billed.").color(c.muted).font(font(13.)));
                }
                if !ready {
                    ui.label("Select a model on a connected, updated TUI.");
                }
            }
            Opponent::Local => {
                ui.label("Take turns on this device. Flip the board whenever you like.");
            }
        }
        title(
            ui,
            if self.next.opponent == Opponent::Local {
                "Bottom side"
            } else {
                "Your color"
            },
            c,
        );
        if let Some(i) = settings::segments(
            ui,
            c,
            &["White", "Random", "Black"],
            if self.random_side {
                1
            } else if self.next.side {
                0
            } else {
                2
            },
        ) {
            self.random_side = i == 1;
            self.next.side = i == 0;
        }
        ui.label(
            RichText::new(if self.data.moves.is_empty() {
                "Choose your side, then tap Play."
            } else {
                "Your current game will be saved in History."
            })
            .color(c.muted)
            .font(font(13.)),
        );
        if ready {
            let r = strip(ui, 48.);
            if action(ui, r, "Play", true, c) {
                if !self.data.moves.is_empty() && !self.save() {
                    return;
                }
                self.cancel(app);
                if self.random_side {
                    self.next.side = getrandom::u32().unwrap_or(0).is_multiple_of(2);
                }
                self.redo.clear();
                self.load_match(self.next.clone());
                self.paused = false;
                self.autosave();
                self.panel = Screen::Board;
            }
        }
    }

    fn design(&mut self, ui: &mut Ui, c: Colors) {
        self.board(ui, ui.available_width().min(230.), false);
        title(ui, "Board palette", c);
        ui.horizontal_wrapped(|ui| {
            for (name, palette) in board::THEMES {
                let (r, _) = ui.allocate_exact_size(vec2(85., 60.), Sense::hover());
                if button(
                    ui,
                    r,
                    name,
                    c.glass,
                    if self.data.palette == palette {
                        c.accent
                    } else {
                        C::TRANSPARENT
                    },
                    12,
                )
                .clicked()
                {
                    self.data.palette = palette;
                    self.autosave();
                }
                for (i, color) in palette.into_iter().enumerate() {
                    ui.painter().circle_filled(
                        r.min + vec2(23. + 19. * i as f32, 19.),
                        10.,
                        board::rgb(color),
                    );
                }
                center_text(ui, section(r, 34., 20.), name, medium(12.), c.text);
            }
        });
        title(ui, "Custom colors", c);
        for (i, name) in ["Light squares", "Dark squares", "Move highlight"]
            .iter()
            .enumerate()
        {
            ui.horizontal(|ui| {
                if ui
                    .color_edit_button_srgb(&mut self.data.palette[i])
                    .changed()
                {
                    self.autosave();
                }
                ui.label(*name);
            });
        }
        if ui
            .checkbox(&mut self.data.coordinates, "Coordinates")
            .changed()
        {
            self.autosave();
        }
        let r = strip(ui, 44.);
        if action(ui, r, "Done", true, c) {
            self.panel = Screen::Board;
        }
    }

    fn games(&mut self, app: &mut Native, ui: &mut Ui, c: Colors) {
        title(ui, "Current moves", c);
        if self.notation.is_empty() {
            ui.label("No moves yet.");
        } else {
            ScrollArea::vertical()
                .max_height(150.)
                .id_salt("full-game")
                .show(ui, |ui| {
                    for (i, pair) in self.notation.chunks(2).enumerate() {
                        ui.label(format!(
                            "{}.    {}    {}",
                            i + 1,
                            pair[0],
                            pair.get(1).map_or("", String::as_str)
                        ));
                    }
                });
        }
        title(ui, "Saved boards", c);
        if self.saves.is_empty() {
            ui.label("Tap Save during a game to keep a position here.");
        }
        let mut open = None;
        for (i, path) in self.saves.iter().enumerate() {
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some((date, time)) = name.get(..19).and_then(|s| s.split_once(' ')) else {
                continue;
            };
            let r = strip(ui, 52.);
            if ui.is_rect_visible(r)
                && ui
                    .push_id(i, |ui| {
                        action(
                            ui,
                            r,
                            &format!("Resume   {date}   ·   {}", time.replace('-', ":")),
                            false,
                            c,
                        )
                    })
                    .inner
            {
                open = Some(i);
            }
        }
        if let Some(index) = open {
            self.cancel(app);
            self.restore(index);
        }
    }
}
