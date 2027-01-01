//! The confirmation screen holds stable file keys. Changing a search or
//! refreshing the browser cannot expand the set of files to remove.
use super::*;
use std::collections::HashSet;
use std::time::SystemTime;

pub(super) struct Entry {
    pub key: String,
    name: String,
    search: String,
    modified: Option<SystemTime>,
    bytes: u64,
    date: String,
}

impl Entry {
    fn matches(&self, q: &str) -> bool {
        self.search.contains(q)
    }
    fn checked(&self, dir: &std::path::Path) -> Result<Document> {
        let doc = Document::open(dir, &self.key)?;
        let meta = dir
            .join(format!("{}.md", self.key))
            .symlink_metadata()
            .map_err(|_| "Note unavailable.")?;
        if !meta.is_file()
            || self.modified.is_none()
            || meta.modified().ok() != self.modified
            || meta.len() != self.bytes
            || doc.title != self.name
        {
            return Err("A note changed. Refresh and review your selection.");
        }
        Ok(doc)
    }
}

#[derive(Default)]
pub(super) struct Library {
    pub notes: Vec<Entry>,
    selecting: bool,
    selected: HashSet<String>,
    pending: Vec<String>,
}
impl Library {
    pub fn add(&mut self, key: String, name: String, m: &fs::Metadata) {
        let modified = m.modified().ok();
        let date = modified
            .map(chrono::DateTime::<chrono::Local>::from)
            .map(|t| t.format("%b %-d, %Y").to_string())
            .unwrap_or_default();
        self.notes.push(Entry {
            key,
            search: name.to_lowercase(),
            name,
            modified,
            bytes: m.len(),
            date,
        });
    }
    pub fn reset(&mut self) {
        self.pending.clear();
        self.selected.clear();
        self.selecting = false;
    }
    pub fn back(&mut self) -> bool {
        if !self.pending.is_empty() {
            self.pending.clear();
            return true;
        }
        if self.selecting {
            self.reset();
            return true;
        }
        false
    }
    fn toggle(&mut self, key: &str) {
        if !self.selected.remove(key) {
            self.selected.insert(key.to_owned());
        }
    }
    fn select_all(&mut self, q: &str) {
        self.selected = self
            .notes
            .iter()
            .filter(|e| e.matches(q))
            .map(|e| e.key.clone())
            .collect();
    }
    fn review(&mut self, q: &str) {
        self.pending = self
            .notes
            .iter()
            .filter(|e| e.matches(q) && self.selected.contains(&e.key))
            .map(|e| e.key.clone())
            .collect();
    }
    fn remove(&mut self, dir: &std::path::Path) -> Result<Vec<String>> {
        let keys = std::mem::take(&mut self.pending);
        let chosen: HashSet<_> = keys.iter().collect();
        let entries: Vec<_> = self
            .notes
            .iter()
            .filter(|e| chosen.contains(&e.key))
            .collect();
        if entries.is_empty() || entries.len() != keys.len() {
            return Err("Review the selection first.");
        }
        // Check the whole selection before removing anything, then check
        // each original again immediately before the unlink.
        for e in &entries {
            e.checked(dir)?;
        }
        for e in entries {
            if e.checked(dir).and_then(|d| d.delete(dir)).is_err() {
                return Err("Deletion stopped. Check the remaining notes.");
            }
        }
        Ok(keys)
    }
}
pub(super) fn pill(ui: &mut Ui, title: &str, bg: C, fg: C) -> bool {
    ui.add(
        egui::Button::new(RichText::new(title).font(medium(14.)).color(fg))
            .fill(bg)
            .corner_radius(13)
            .min_size(vec2(40., 39.)),
    )
    .clicked()
}

fn book(ui: &Ui, r: Rect, accent: C, base: C) {
    let body = Rect::from_center_size(r.center(), vec2(31., 39.));
    let painter = ui.painter();
    painter.rect_filled(body, 5, mix(base, accent, 0.22));
    painter.rect_filled(
        body.shrink2(vec2(2., 2.)).translate(vec2(0., 2.)),
        4,
        mix(base, accent, 0.58),
    );
    let cover = Rect::from_min_max(body.min, body.max - vec2(0., 4.));
    painter.rect_filled(cover, 4, mix(base, accent, 0.35));
    painter.vline(cover.left() + 5., cover.y_range(), Stroke::new(1., base));
    for (y, width) in [(11., 14.), (16., 10.)] {
        painter.line_segment(
            [cover.min + vec2(10., y), cover.min + vec2(10. + width, y)],
            Stroke::new(1.5, accent),
        );
    }
    let p = cover.min + vec2(18., 26.);
    painter.add(egui::Shape::convex_polygon(
        vec![
            p,
            p + vec2(6., 0.),
            p + vec2(6., 11.),
            p + vec2(3., 8.),
            p + vec2(0., 11.),
        ],
        accent,
        Stroke::NONE,
    ));
}

impl Notebook {
    pub(super) fn browse(&mut self, ui: &mut Ui, c: Colors) {
        if !self.library.pending.is_empty() {
            self.confirm(ui, c);
            return;
        }
        let selecting = self.library.selecting;
        ui.horizontal_wrapped(|ui| {
            if selecting {
                if pill(ui, "Cancel", c.glass, c.text) {
                    self.library.reset();
                }
                ui.label(
                    RichText::new(format!("{} selected", self.library.selected.len()))
                        .font(medium(15.))
                        .color(c.accent),
                );
            } else {
                if pill(ui, "+  New note", c.accent, c.on_accent) {
                    self.current = Some(Document::new(""));
                    self.editing = true;
                    self.error = "";
                }
                if !self.library.notes.is_empty() && pill(ui, "Select", c.glass, c.text) {
                    self.library.selecting = true;
                }
                let (r, _) = ui.allocate_exact_size(Vec2::splat(40.), Sense::hover());
                if icon_button(
                    ui,
                    r,
                    "Refresh",
                    "\u{e5d5}",
                    c.muted,
                    C::TRANSPARENT,
                    C::TRANSPARENT,
                )
                .clicked()
                {
                    self.refresh();
                }
            }
        });
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::hover());
        ui.painter().rect_filled(r, 13, c.glass);
        icon(
            ui,
            Rect::from_center_size(r.left_center() + vec2(21., 0.), Vec2::splat(24.)),
            "\u{e8b6}",
            20.,
            c.muted,
        );
        let mut field = child(
            ui,
            Rect::from_min_max(r.min + vec2(40., 10.), r.max - vec2(8., 4.)),
            "search-notebook",
        );
        if field
            .add(
                TextEdit::singleline(&mut self.query)
                    .frame(Frame::NONE)
                    .hint_text("Search your notes")
                    .char_limit(128)
                    .desired_width(f32::INFINITY),
            )
            .changed()
        {
            self.library.selected.clear();
        }
        let q = self.query.trim().to_lowercase();
        let count = self.library.notes.iter().filter(|e| e.matches(&q)).count();
        if selecting {
            ui.horizontal_wrapped(|ui| {
                let all = count > 0 && self.library.selected.len() == count;
                if pill(
                    ui,
                    if all { "Clear all" } else { "Select all" },
                    c.surface,
                    c.text,
                ) {
                    if all {
                        self.library.selected.clear();
                    } else {
                        self.library.select_all(&q);
                    }
                }
                let n = self.library.selected.len();
                ui.add_enabled_ui(n > 0, |ui| {
                    if pill(
                        ui,
                        &format!("Delete ({n})"),
                        mix(c.base, c.error, 0.14),
                        c.error,
                    ) {
                        self.library.review(&q);
                    }
                });
            });
        } else if count > 0 {
            ui.label(
                RichText::new(format!(
                    "{}  ·  {count}",
                    if q.is_empty() {
                        "Saved notes"
                    } else {
                        "Matches"
                    }
                ))
                .font(medium(13.))
                .color(c.muted),
            );
        }
        if count == 0 {
            ui.add_space(14.);
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(48., 56.), Sense::hover());
                book(ui, r, c.accent, c.base);
                if q.is_empty() {
                    ui.label(RichText::new("Start your notebook").font(bold(18.)));
                    ui.label(
                        RichText::new("Write a note here or save a reply from chat.")
                            .color(c.muted),
                    );
                } else {
                    ui.label("No matching notes");
                    if ui.link("Clear search").clicked() {
                        self.query.clear();
                    }
                }
            });
            return;
        }
        let mut open = None;
        let mut trash = None;
        ScrollArea::vertical()
            .id_salt(("notebooks", &q))
            .show(ui, |ui| {
                for e in self.library.notes.iter().filter(|e| e.matches(&q)) {
                    let (r, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 78.), Sense::hover());
                    if !ui.is_rect_visible(r) {
                        continue;
                    }
                    let checked = self.library.selected.contains(&e.key);
                    ui.push_id(&e.key, |ui| {
                        let fill = if checked {
                            mix(c.surface, c.accent, 0.12)
                        } else {
                            c.surface
                        };
                        ui.painter().rect(
                            r,
                            16,
                            fill,
                            Stroke::new(1., if checked { c.accent } else { c.border }),
                            egui::StrokeKind::Inside,
                        );
                        let (main, del) = r.split_left_right_at_x(r.right() - 50.);
                        if button(
                            ui,
                            if selecting { r } else { main },
                            &e.name,
                            C::TRANSPARENT,
                            C::TRANSPARENT,
                            16,
                        )
                        .on_hover_text(&e.name)
                        .clicked()
                        {
                            open = Some(e.key.clone());
                        }
                        let lead =
                            Rect::from_center_size(r.left_center() + vec2(27., 0.), vec2(46., 54.));
                        if selecting {
                            icon(
                                ui,
                                lead,
                                if checked { "\u{e834}" } else { "\u{e835}" },
                                24.,
                                if checked { c.accent } else { c.muted },
                            );
                        } else {
                            book(ui, lead, c.accent, c.surface);
                            if icon_button(
                                ui,
                                Rect::from_center_size(del.center(), Vec2::splat(42.)),
                                "Delete note",
                                "\u{e872}",
                                c.muted,
                                C::TRANSPARENT,
                                C::TRANSPARENT,
                            )
                            .clicked()
                            {
                                trash = Some(e.key.clone());
                            }
                        }
                        let text = Rect::from_min_max(
                            r.min + vec2(56., 8.),
                            r.max - vec2(if selecting { 12. } else { 50. }, 8.),
                        );
                        let mut title = egui::text::LayoutJob::simple(
                            e.name.clone(),
                            medium(15.),
                            c.text,
                            text.width().max(1.),
                        );
                        title.wrap.max_rows = 2;
                        let galley = ui.painter().layout_job(title);
                        let top = r.center().y - (galley.size().y + 22.) * 0.5;
                        ui.painter().with_clip_rect(text).galley(
                            pos2(text.left(), top),
                            galley,
                            c.text,
                        );
                        line(
                            ui,
                            section(text, text.height() - 20., 20.),
                            &e.date,
                            font(12.),
                            c.muted,
                        );
                    });
                }
            });
        if let Some(key) = trash {
            self.library.pending = vec![key];
        }
        if let Some(key) = open {
            if selecting {
                self.library.toggle(&key);
            } else {
                match Document::open(&root(), &key) {
                    Ok(doc) => {
                        self.current = Some(doc);
                        self.error = "";
                        self.deleting = false;
                    }
                    Err(e) => self.error = e,
                }
            }
        }
    }
    fn confirm(&mut self, ui: &mut Ui, c: Colors) {
        let n = self.library.pending.len();
        ui.add_space(8.);
        ui.label(
            RichText::new(if n == 1 {
                "Delete this note?".to_owned()
            } else {
                format!("Delete {n} notes?")
            })
            .font(bold(21.)),
        );
        ui.label(RichText::new("This permanently removes the selected notes from this device. Your chats stay intact.").color(c.muted));
        let keys: HashSet<_> = self.library.pending.iter().collect();
        ScrollArea::vertical()
            .id_salt("remove-review")
            .max_height((ui.available_height() - 64.).max(24.))
            .show(ui, |ui| {
                for e in self.library.notes.iter().filter(|e| keys.contains(&e.key)) {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(26.), Sense::hover());
                        icon(ui, r, "\u{e865}", 17., c.muted);
                        ui.add(egui::Label::new(RichText::new(&e.name).font(medium(15.))).wrap());
                    });
                }
            });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if pill(ui, "Cancel", c.glass, c.text) {
                self.library.pending.clear();
            } else if pill(
                ui,
                "Delete permanently",
                mix(c.surface, c.error, 0.16),
                c.error,
            ) {
                let result = self.library.remove(&root());
                self.refresh();
                match result {
                    Ok(keys) => self
                        .saved
                        .retain(|_, v| v.as_ref().is_none_or(|key| !keys.contains(key))),
                    Err(e) => self.error = e,
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::default();
        for (key, title) in [
            ("alpha", "Rust patterns"),
            ("beta", "Rust tasks"),
            ("other", "HTTP"),
        ] {
            let file = dir.path().join(format!("{key}.md"));
            fs::write(&file, format!("# {title}\n\nTest")).unwrap();
            lib.add(key.into(), title.into(), &file.metadata().unwrap());
        }
        lib.selecting = true;
        (dir, lib)
    }
    #[test]
    fn filtered_selection_cancel_toggle_and_confirm() {
        let (dir, mut lib) = setup();
        lib.select_all("rust");
        lib.review("rust");
        assert_eq!(lib.pending, ["alpha", "beta"]);
        assert!(lib.back());
        assert!(lib.remove(dir.path()).is_err());
        assert!(dir.path().join("alpha.md").exists());
        lib.toggle("alpha");
        assert_eq!(lib.selected.len(), 1);
        lib.toggle("alpha");
        lib.toggle("other");
        lib.review("rust");
        assert_eq!(lib.remove(dir.path()).unwrap(), ["alpha", "beta"]);
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
        assert!(dir.path().join("other.md").exists());
    }
    #[test]
    fn stale_selection_prevents_batch_and_single_removal_requires_review() {
        let (dir, mut lib) = setup();
        lib.select_all("");
        lib.review("");
        fs::write(dir.path().join("beta.md"), "changed").unwrap();
        assert!(lib.remove(dir.path()).is_err());
        assert_eq!(dir.path().read_dir().unwrap().count(), 3);
        lib.reset();
        lib.pending.push("alpha".into());
        lib.remove(dir.path()).unwrap();
        assert!(!dir.path().join("alpha.md").exists());
        assert_eq!(dir.path().read_dir().unwrap().count(), 2);
    }
}
