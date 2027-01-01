//! Owner-managed study material. A note is Markdown, including any validated
//! card fences. Notebook data is separate from context and model memory.
use super::*;
mod library;
use std::collections::HashMap;
use std::{fs, io::Read, path::PathBuf};

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Default)]
pub(super) struct Notebook {
    library: library::Library,
    query: String,
    current: Option<Document>,
    editing: bool,
    deleting: bool,
    pub error: &'static str,
    pub review: Option<String>,
    saved: HashMap<egui::Id, Option<String>>,
}
struct Document {
    key: String,
    title: String,
    body: String,
    original: Option<String>,
}

fn root() -> PathBuf {
    memory::root().with_file_name("notebooks")
}
fn title(body: &str) -> String {
    let first = body
        .lines()
        .find(|v| !v.trim().is_empty())
        .unwrap_or("")
        .trim();
    let candidate = if first.starts_with("# ") {
        None
    } else if let Some((_, fence)) = body.split_once("```exoflow") {
        serde_json::Deserializer::from_str(fence)
            .into_iter::<Value>()
            .next()
            .and_then(|item| item.ok())
            .and_then(|v| v["title"].as_str().map(str::to_owned))
    } else {
        None
    };
    let t = candidate
        .as_deref()
        .unwrap_or(first)
        .trim_matches(['#', '*', ' ', '`']);
    if t.is_empty() {
        "Untitled note".to_owned()
    } else {
        t.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .chars()
            .take(84)
            .collect()
    }
}

impl Document {
    fn new(body: &str) -> Self {
        Self {
            key: String::new(),
            title: if body.is_empty() {
                String::new()
            } else {
                title(body)
            },
            body: body.to_owned(),
            original: None,
        }
    }
    fn open(dir: &std::path::Path, key: &str) -> Result<Self> {
        let raw = memory::read(dir, key)?.ok_or("Note no longer exists.")?;
        let (title, body) = if let Some((heading, body)) =
            raw.strip_prefix("# ").and_then(|v| v.split_once("\n\n"))
        {
            (heading.to_owned(), body.to_owned())
        } else {
            (title(&raw), raw.clone())
        };
        Ok(Self {
            key: key.to_owned(),
            title,
            body,
            original: Some(raw),
        })
    }
    fn save(&mut self, dir: &std::path::Path) -> Result<bool> {
        if self.title.trim().is_empty() || self.body.trim().is_empty() {
            return Err("Enter a title and some content.");
        }
        if self.key.is_empty() {
            memory::safe(dir)?;
            let entries = match fs::read_dir(dir) {
                Ok(entries) => Some(entries),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(_) => return Err("Cannot check existing notes."),
            };
            for entry in entries.into_iter().flatten().flatten() {
                let name = entry.file_name();
                let Some(key) = name.to_str().and_then(|s| s.strip_suffix(".md")) else {
                    continue;
                };
                let Ok(existing) = Self::open(dir, key) else {
                    continue;
                };
                if self.body.trim().lines().eq(existing.body.trim().lines()) {
                    *self = existing;
                    return Ok(false);
                }
            }
            let mut random = [0u8; 8];
            getrandom::fill(&mut random).map_err(|_| "Unable to create a note ID.")?;
            self.key = format!(
                "{}-{}",
                chrono::Utc::now().timestamp_millis(),
                hex::encode(random)
            );
        }
        let raw = format!("# {}\n\n{}", self.title.trim(), self.body);
        memory::save(dir, &self.key, &raw, self.original.as_deref())?;
        self.original = Some(raw);
        Ok(true)
    }
    fn delete(&self, dir: &std::path::Path) -> Result<()> {
        if self.original.is_none() || memory::read(dir, &self.key)? != self.original {
            return Err("This note changed. Reopen it first.");
        }
        fs::remove_file(dir.join(format!("{}.md", self.key)))
            .map_err(|_| "Could not delete this note.")
    }
}
impl Notebook {
    pub fn refresh(&mut self) {
        if self.editing {
            return;
        }
        self.current = None;
        self.deleting = false;
        self.error = "";
        self.library = Default::default();
        let dir = root();
        if let Err(e) = memory::safe(&dir) {
            self.error = e;
            return;
        }
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => {
                self.error = "Cannot open Notebook.";
                return;
            }
        };
        for entry in entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        {
            let Some(key) = entry
                .file_name()
                .to_str()
                .and_then(|s| s.strip_suffix(".md"))
                .filter(|s| memory::valid(s))
                .map(str::to_owned)
            else {
                continue;
            };
            let mut prefix = [0; 512];
            let Ok(n) = fs::File::open(entry.path()).and_then(|mut f| f.read(&mut prefix)) else {
                continue;
            };
            let name = title(&String::from_utf8_lossy(&prefix[..n]));
            if let Ok(m) = entry.metadata() {
                self.library.add(key, name, &m);
            }
            if self.library.notes.len() >= 1024 {
                self.error = "Showing the first 1,024 notes.";
                break;
            }
        }
        self.library
            .notes
            .sort_unstable_by(|a, b| b.key.cmp(&a.key));
    }

    pub fn offer(
        &mut self,
        ui: &mut Ui,
        c: Colors,
        body: &str,
        suggest: bool,
        notice: &mut String,
    ) -> bool {
        let id = ui.make_persistent_id(("save-note", body));
        if self.saved.len() > 512 {
            self.saved.clear();
        }
        match self.saved.get(&id) {
            Some(Some(key)) => {
                if ui.button("Open saved note").clicked() {
                    if self.editing {
                        *notice = "Finish your current notebook edit first.".into();
                        return false;
                    }
                    match Document::open(&root(), key) {
                        Ok(doc) => {
                            self.current = Some(doc);
                            self.library.reset();
                            self.deleting = false;
                            self.error = "";
                            return true;
                        }
                        Err(e) => {
                            *notice = e.into();
                            self.saved.remove(&id);
                        }
                    }
                }
                return false;
            }
            _ => {}
        }
        let mut save = false;
        if suggest && !matches!(self.saved.get(&id), Some(None)) {
            Frame::new()
                .fill(c.surface)
                .inner_margin(12)
                .corner_radius(15)
                .stroke(Stroke::new(1., c.border))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(22.), Sense::hover());
                        icon(ui, r, "\u{e865}", 19., c.accent);
                        ui.label(RichText::new("Save to Notebook?").font(bold(16.)));
                    });
                    ui.label(
                        RichText::new("Keep this reply and its interactive cards on this device.")
                            .font(font(13.))
                            .color(c.muted),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Not now").clicked() {
                            self.saved.insert(id, None);
                        }
                        save = ui
                            .add(
                                egui::Button::new(RichText::new("Save note").color(c.on_accent))
                                    .fill(c.accent)
                                    .corner_radius(16),
                            )
                            .clicked();
                    });
                });
        } else if body.contains("```exoflow") && !self.saved.contains_key(&id) {
            save = ui
                .button(RichText::new("Save to Notebook").color(c.accent))
                .clicked();
        } else {
            let (r, _) = ui.allocate_exact_size(Vec2::splat(34.), Sense::hover());
            save = icon_button(
                ui,
                r,
                "Save to Notebook",
                "\u{e867}",
                c.muted,
                C::TRANSPARENT,
                C::TRANSPARENT,
            )
            .on_hover_text("Save to Notebook")
            .clicked();
        }
        if save {
            let mut doc = Document::new(body);
            match doc.save(&root()) {
                Ok(created) => {
                    self.saved.insert(id, Some(doc.key));
                    *notice = if created {
                        "Saved to Notebook"
                    } else {
                        "Already saved in Notebook"
                    }
                    .into();
                }
                Err(e) => *notice = e.into(),
            }
        }
        false
    }

    pub fn back(&mut self) -> bool {
        if self.deleting {
            self.deleting = false;
            return true;
        }
        if self.current.is_some() && !self.editing {
            self.refresh();
            return true;
        }
        self.library.back()
    }
    pub fn cancel_action(&mut self) -> bool {
        if self.deleting {
            self.deleting = false;
            return true;
        }
        self.current.is_none() && self.library.back()
    }
    pub fn show(&mut self, ui: &mut Ui, c: Colors) {
        if !self.error.is_empty() {
            ui.label(RichText::new(self.error).color(c.error));
        }
        if self.current.is_none() {
            self.browse(ui, c);
            return;
        }
        let mut leave = false;
        let doc = self.current.as_mut().unwrap();
        if self.editing {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Cancel").clicked() {
                    self.editing = false;
                    leave = true;
                }
                if ui.button("Save").clicked() {
                    match doc.save(&root()) {
                        Ok(_) => {
                            self.error = "";
                            self.editing = false;
                        }
                        Err(e) => self.error = e,
                    }
                }
            });
            ui.add(
                TextEdit::singleline(&mut doc.title)
                    .hint_text("Title")
                    .char_limit(100)
                    .desired_width(f32::INFINITY),
            );
            ScrollArea::vertical().id_salt("note-edit").show(ui, |ui| {
                ui.add(
                    TextEdit::multiline(&mut doc.body)
                        .desired_rows(16)
                        .desired_width(f32::INFINITY)
                        .hint_text("Write Markdown or paste a lesson…")
                        .char_limit(512 * 1024),
                );
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                if self.deleting {
                    ui.label(RichText::new("Permanently delete this note?").color(c.error));
                    if ui.button("Cancel").clicked() {
                        self.deleting = false;
                    }
                    if ui.button(RichText::new("Delete").color(c.error)).clicked() {
                        match doc.delete(&root()) {
                            Ok(()) => {
                                leave = true;
                                self.saved.retain(|_, v| v.as_ref() != Some(&doc.key));
                            }
                            Err(e) => self.error = e,
                        }
                    }
                } else {
                    leave = library::pill(ui, "All notes", c.glass, c.text);
                    if library::pill(ui, "Edit source", c.glass, c.text) {
                        self.editing = true;
                    }
                    if library::pill(ui, "Delete", mix(c.surface, c.error, 0.10), c.error) {
                        self.deleting = true;
                    }
                }
            });
            ScrollArea::vertical()
                .id_salt(("note-view", &doc.key))
                .show(ui, |ui| {
                    if title(&doc.body) != doc.title
                        || !doc.body.contains("```exoflow")
                        || doc.body.trim_start().starts_with("# ")
                    {
                        ui.add(egui::Label::new(RichText::new(&doc.title).font(bold(20.))).wrap());
                    }
                    let mut actions = cards::Actions::default();
                    let mut notice = String::new();
                    ui.push_id(&doc.key, |ui| {
                        let body = doc
                            .body
                            .split_once('\n')
                            .filter(|(line, _)| line.trim().strip_prefix("# ") == Some(&doc.title))
                            .map_or(doc.body.as_str(), |(_, body)| body.trim_start_matches('\n'));
                        chat::markdown::render(ui, c, body, &mut notice, &mut actions, false)
                    });
                    if let Some(detail) = actions.copy {
                        chat::copy_text(ui, &detail, "Detail", &mut notice);
                    }
                    self.review = actions.draft;
                    if !notice.is_empty() {
                        ui.label(notice);
                    }
                });
        }
        if leave {
            self.refresh();
        }
    }
}

#[test]
fn notebook_keeps_interactive_markdown_and_refuses_stale_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let body = "Lesson\n```exoflow\n{\"title\":\"Geometry\",\"blocks\":[{\"type\":\"triangle\",\"a\":3,\"b\":4}]}\n```";
    let mut doc = Document::new(body);
    doc.save(tmp.path()).unwrap();
    let mut duplicate = Document::new(&body.replace("\n", "\r\n"));
    assert!(!duplicate.save(tmp.path()).unwrap());
    assert_eq!(duplicate.key, doc.key);
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 1);
    let mut restored = Document::open(tmp.path(), &doc.key).unwrap();
    assert_eq!(restored.title, "Geometry");
    assert_eq!(restored.body, body);
    restored.body = "Edited".to_owned();
    restored.save(tmp.path()).unwrap();
    assert!(doc.delete(tmp.path()).is_err());
    assert!(doc.save(tmp.path()).is_err());
    restored.delete(tmp.path()).unwrap();
    assert!(Document::open(tmp.path(), "../../etc").is_err());
}

#[test]
fn card_title_survives_embedded_markdown_fences() {
    let body = "Intro\n```exoflow\n{\"title\":\"Lesson\",\"text\":\"```js\\nlet x\\n```\"}\n```";
    assert_eq!(title(body), "Lesson");
}
