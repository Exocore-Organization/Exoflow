//! Edit the same named Markdown notes that memory-exocore reads. Only the
//! owner can save edits through this screen. Never submit a note as a prompt.
use super::*;
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
const MAX: usize = 512 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

pub(super) fn root() -> PathBuf {
    #[cfg(target_os = "android")]
    return crate::private_root().join("home/exocore/exoflow/memory");
    #[cfg(not(target_os = "android"))]
    crate::private_root().with_file_name("memory")
}

// The SDK resolves global note names in lowercase even on case-sensitive filesystems.
fn new_name(input: &str) -> String {
    input.trim().to_ascii_lowercase().replace(' ', "-")
}
pub(super) fn valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 80
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
pub(super) fn safe(root: &Path) -> Result<()> {
    for p in root.ancestors() {
        // Android owns the directories above getFilesDir(), which can be aliases.
        #[cfg(target_os = "android")]
        if p == crate::native_android::private_home() {
            break;
        }
        match p.symlink_metadata() {
            Ok(m) if m.file_type().is_dir() => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            _ => return Err("Notes folder must be a local directory without links."),
        }
    }
    Ok(())
}
pub(super) fn read(root: &Path, name: &str) -> Result<Option<String>> {
    if !valid(name) {
        return Err("Use letters, numbers, underscores or hyphens for the note name.");
    }
    safe(root)?;
    let path = root.join(format!("{name}.md"));
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Ok(m) if m.is_file() && m.len() <= MAX as u64 => {}
        _ => return Err("Cannot open links, inaccessible notes or notes over 512 KiB."),
    }
    let mut s = String::new();
    fs::File::open(path)
        .and_then(|f| f.take(MAX as u64 + 1).read_to_string(&mut s))
        .map_err(|_| "Cannot read this note as UTF-8.")?;
    if s.len() > MAX {
        return Err("Note exceeds 512 KiB.");
    }
    Ok(Some(s))
}
pub(super) fn save(root: &Path, name: &str, content: &str, before: Option<&str>) -> Result<()> {
    if content.len() > MAX {
        return Err("Shorten this note to 512 KiB.");
    }
    if read(root, name)?.as_deref() != before {
        return Err("This note has changed or already exists. Review the saved version first.");
    }
    let error = "Could not save the note. Check storage permissions.";
    fs::create_dir_all(root).map_err(|_| error)?;
    safe(root)?;
    let mut stage = tempfile::NamedTempFile::new_in(root).map_err(|_| error)?;
    stage
        .write_all(content.as_bytes())
        .and_then(|_| stage.as_file().sync_all())
        .map_err(|_| error)?;
    let path = root.join(format!("{name}.md"));
    if before.is_none() {
        stage.persist_noclobber(path).map_err(|_| error)?;
    } else {
        stage.persist(path).map_err(|_| error)?;
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Notes {
    names: Vec<String>,
    query: String,
    editing: bool,
    name: String,
    draft: String,
    original: Option<String>,
    error: &'static str,
}
impl Notes {
    pub(super) fn refresh(&mut self) {
        if self.editing {
            return;
        }
        self.names.clear();
        self.error = "";
        let dir = root();
        if let Err(e) = safe(&dir) {
            self.error = e;
            return;
        }
        match fs::read_dir(dir) {
            Ok(entries) => {
                for item in entries.flatten() {
                    if item.file_type().is_ok_and(|t| t.is_file())
                        && let Some(name) = item
                            .file_name()
                            .to_str()
                            .and_then(|s| s.strip_suffix(".md"))
                            .filter(|v| valid(v))
                    {
                        self.names.push(name.to_owned());
                        if self.names.len() >= 1024 {
                            self.error = "Showing the first 1,024 notes.";
                            break;
                        }
                    }
                }
                self.names.sort();
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            _ => self.error = "Could not list saved notes.",
        }
    }
    fn edit(&mut self, name: &str, original: Option<String>) {
        self.editing = true;
        self.name = name.into();
        self.draft = original.clone().unwrap_or_default();
        self.original = original;
        self.error = "";
    }
    fn editor(&mut self, ui: &mut Ui, c: Colors, compact: bool) {
        let frame = Frame::new()
            .fill(c.surface)
            .stroke(Stroke::new(1., c.border))
            .corner_radius(12)
            .inner_margin(9);
        ui.add_enabled(
            self.original.is_none(),
            TextEdit::singleline(&mut self.name)
                .frame(frame)
                .font(medium(16.))
                .hint_text("Note name")
                .desired_width(f32::INFINITY)
                .char_limit(80),
        );
        let target = if self.original.is_some() {
            self.name.clone()
        } else {
            new_name(&self.name)
        };
        {
            let preview = if target.is_empty() {
                "Use a short name, like project-notes".into()
            } else if valid(&target) {
                format!("{target}.md")
            } else {
                "Use letters, numbers, underscores or hyphens.".into()
            };
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.), Sense::hover());
            line(
                ui,
                left_pad(r, 5.),
                &preview,
                font(12.),
                if target.is_empty() || valid(&target) {
                    c.muted
                } else {
                    c.error
                },
            );
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(
                    egui::Button::new("Cancel")
                        .min_size(vec2(74., 38.))
                        .corner_radius(14)
                        .fill(c.glass),
                )
                .clicked()
            {
                self.editing = false;
                self.refresh();
            }
            if ui
                .add_enabled(
                    valid(&target) && self.draft.len() <= MAX,
                    egui::Button::new(RichText::new("Save note").color(c.on_accent))
                        .fill(c.accent)
                        .corner_radius(14)
                        .min_size(vec2(96., 38.)),
                )
                .clicked()
            {
                match save(&root(), &target, &self.draft, self.original.as_deref()) {
                    Ok(()) => {
                        self.editing = false;
                        self.query.clear();
                        self.refresh();
                    }
                    Err(e) => self.error = e,
                }
            }
            let bytes = self.draft.len();
            ui.label(
                RichText::new(if bytes > MAX {
                    "Over 512 KiB".into()
                } else {
                    format!("{bytes} bytes")
                })
                .font(font(12.))
                .color(if bytes > MAX { c.error } else { c.muted }),
            );
        });
        let mut body = |ui: &mut Ui| {
            ui.add(
                TextEdit::multiline(&mut self.draft)
                    .desired_width(f32::INFINITY)
                    .frame(frame)
                    .desired_rows(12)
                    .char_limit(MAX)
                    .hint_text("What should ExoFlow remember?"),
            );
        };
        if compact {
            body(ui);
        } else {
            ScrollArea::vertical().id_salt("note-editor").show(ui, body);
        }
    }
    fn empty(&mut self, ui: &mut Ui, c: Colors, filtered: bool) {
        ui.add_space(((ui.clip_rect().height() - 380.) * 0.18).clamp(4., 70.));
        ui.vertical_centered(|ui| {
            let (mark, _) = ui.allocate_exact_size(vec2(84., 76.), Sense::hover());
            let page = Rect::from_center_size(mark.center(), vec2(52., 58.));
            ui.painter().rect_filled(
                page.translate(vec2(8., -6.)),
                11,
                mix(c.base, c.accent, 0.38),
            );
            ui.painter().rect(
                page,
                11,
                c.surface,
                Stroke::new(1., c.border),
                egui::StrokeKind::Inside,
            );
            if filtered {
                icon(ui, page, "\u{e8b6}", 26., c.text);
            } else {
                for (y, w, ink) in [
                    (12., 18., c.accent),
                    (24., 32., c.muted),
                    (32., 25., c.muted),
                    (40., 29., c.muted),
                ] {
                    ui.painter().rect_filled(
                        Rect::from_min_size(page.min + vec2(10., y), vec2(w, 3.)),
                        2,
                        ink,
                    );
                }
            }
            if filtered {
                ui.label(
                    RichText::new("No matching notes")
                        .font(bold(18.))
                        .color(c.text),
                );
                if ui
                    .add(
                        egui::Button::new("Clear search")
                            .fill(c.glass)
                            .corner_radius(16)
                            .min_size(vec2(124., 40.)),
                    )
                    .clicked()
                {
                    self.query.clear();
                }
                return;
            }
            ui.label(
                RichText::new("Your first memory")
                    .font(bold(20.))
                    .color(c.text),
            );
            ui.label(
                RichText::new(
                    "Save writing preferences or project conventions for future conversations.",
                )
                .font(font(14.))
                .color(c.muted),
            );
            ui.add_space(6.);
            for (title, name, glyph) in [
                ("Preferences", "preferences", "\u{e8b8}"),
                ("Project notes", "project", "\u{e2c8}"),
            ] {
                let (r, _) = ui
                    .allocate_exact_size(vec2(ui.available_width().min(320.), 46.), Sense::hover());
                if button(ui, r, &format!("Create {title}"), c.surface, c.border, 14).clicked() {
                    self.edit(name, None);
                }
                icon(
                    ui,
                    Rect::from_center_size(r.left_center() + vec2(23., 0.), Vec2::splat(24.)),
                    glyph,
                    20.,
                    c.text,
                );
                line(
                    ui,
                    Rect::from_min_max(r.min + vec2(43., 0.), r.max - vec2(40., 0.)),
                    title,
                    medium(14.),
                    c.text,
                );
                icon(
                    ui,
                    Rect::from_center_size(r.right_center() - vec2(22., 0.), Vec2::splat(24.)),
                    "\u{e145}",
                    19.,
                    c.muted,
                );
            }
        });
    }
    pub(super) fn show(&mut self, ui: &mut Ui, c: Colors) {
        ui.spacing_mut().item_spacing.y = 6.;
        // After the mobile keyboard opens, scroll controls with the editor
        // instead of squeezing its text into a zero-height inner viewport.
        if ui.available_height() < 260. || ui.available_width() < 250. {
            ScrollArea::vertical()
                .id_salt(("notes-compact", self.editing))
                .auto_shrink([false, false])
                .show(ui, |ui| self.content(ui, c, true));
        } else {
            self.content(ui, c, false);
        }
    }

    fn content(&mut self, ui: &mut Ui, c: Colors, compact: bool) {
        if !self.error.is_empty() {
            ui.colored_label(c.error, self.error);
        }
        if self.editing {
            self.editor(ui, c, compact);
            return;
        }
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::hover());
        let add = Rect::from_min_size(r.min, vec2(120., 42.));
        if button(ui, add, "New note", c.accent, C::TRANSPARENT, 16).clicked() {
            self.edit("", None);
        }
        icon(
            ui,
            Rect::from_center_size(add.left_center() + vec2(21., 0.), Vec2::splat(22.)),
            "\u{e145}",
            20.,
            c.on_accent,
        );
        line(ui, left_pad(add, 37.), "New note", medium(14.), c.on_accent);
        let refresh = Rect::from_min_size(r.right_top() - vec2(42., 0.), Vec2::splat(42.));
        if icon_button(
            ui,
            refresh,
            "Refresh notes",
            "\u{e5d5}",
            c.text,
            c.glass,
            c.border,
        )
        .clicked()
        {
            self.refresh();
        }
        let count = self.names.len();
        let counter = if count == 1 {
            "1 note".into()
        } else {
            format!("{count} notes")
        };
        line(
            ui,
            Rect::from_min_max(add.right_top() + vec2(12., 0.), refresh.left_bottom()),
            &counter,
            font(13.),
            c.muted,
        );
        ui.add_space(4.);
        let (search, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
        ui.painter().rect_filled(search, 14, c.glass);
        icon(
            ui,
            Rect::from_center_size(search.left_center() + vec2(22., 0.), Vec2::splat(22.)),
            "\u{e8b6}",
            20.,
            c.muted,
        );
        let mut field = Rect::from_min_max(search.min + vec2(40., 11.), search.max - vec2(10., 4.));
        if !self.query.is_empty() {
            let clear = Rect::from_min_size(search.right_top() - vec2(44., 0.), Vec2::splat(44.));
            if icon_button(
                ui,
                clear,
                "Clear search",
                "\u{e5cd}",
                c.muted,
                C::TRANSPARENT,
                C::TRANSPARENT,
            )
            .clicked()
            {
                self.query.clear();
            }
            field.max.x = clear.left();
        }
        let mut input = child(ui, field, "search-notes");
        input.add(
            TextEdit::singleline(&mut self.query)
                .desired_width(f32::INFINITY)
                .font(font(15.))
                .frame(Frame::NONE)
                .hint_text("Search notes")
                .char_limit(80),
        );
        if compact {
            self.list(ui, c);
        } else {
            ScrollArea::vertical()
                .id_salt("notes")
                .auto_shrink([false, false])
                .show(ui, |ui| self.list(ui, c));
        }
    }

    fn list(&mut self, ui: &mut Ui, c: Colors) {
        let needle = self.query.trim().to_ascii_lowercase();
        ui.add_space(3.);
        ui.label(
            RichText::new("Shared with the local agent. Keep passwords and keys out of notes.")
                .font(font(13.))
                .color(c.muted),
        );
        ui.add_space(5.);
        let mut any = false;
        for i in 0..self.names.len() {
            let name = &self.names[i];
            if !needle.is_empty() && !name.to_ascii_lowercase().contains(&needle) {
                continue;
            }
            any = true;
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.), Sense::hover());
            if !ui.is_rect_visible(r) {
                continue;
            }
            let clicked = button(
                ui,
                r,
                &format!("Edit {name}"),
                c.surface,
                C::TRANSPARENT,
                14,
            )
            .on_hover_text(name)
            .clicked();
            let tile = Rect::from_center_size(r.left_center() + vec2(24., 0.), Vec2::splat(32.));
            ui.painter()
                .rect_filled(tile, 10, mix(c.surface, c.accent, 0.16));
            icon(ui, tile, "\u{e873}", 18., c.text);
            line(
                ui,
                Rect::from_min_max(r.min + vec2(52., 0.), r.max - vec2(38., 0.)),
                name,
                medium(15.),
                c.text,
            );
            icon(
                ui,
                Rect::from_center_size(r.right_center() - vec2(22., 0.), Vec2::splat(24.)),
                "\u{e5cc}",
                20.,
                c.muted,
            );
            if clicked {
                let name = name.clone();
                match read(&root(), &name) {
                    Ok(Some(s)) => self.edit(&name, Some(s)),
                    Ok(None) => self.error = "Note removed. Refresh the list.",
                    Err(e) => self.error = e,
                }
            }
        }
        if !any {
            self.empty(ui, c, !needle.is_empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn memory_conflicts_and_unsupported_paths() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("memory");
        assert_eq!(new_name(" Team Notes "), "team-notes");
        save(&root, &new_name("Project"), "first", None).unwrap();
        assert!(save(&root, "project", "duplicate", None).is_err());
        save(&root, "project", "updated", Some("first")).unwrap();
        assert!(save(&root, "project", "stale", Some("first")).is_err());
        assert_eq!(read(&root, "project").unwrap().as_deref(), Some("updated"));
        assert!(save(&root, "../escape", "x", None).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("project.md"), root.join("link.md")).unwrap();
            assert!(read(&root, "link").is_err());
        }
    }
}
