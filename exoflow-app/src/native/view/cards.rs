//! Native, data-only views. No model-supplied callbacks, executable markup,
//! paths or URLs. The sole outward actions are copy and filling a draft.
use super::*;
use serde::Deserialize;
use std::{collections::VecDeque, sync::Arc};
mod charts;
mod compact;
mod math;
mod study;
pub(super) use compact::report;
pub(super) use math::equation;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Card {
    title: String,
    #[serde(default)]
    subtitle: String,
    #[serde(default)]
    color: String,
    #[serde(default)]
    blocks: Vec<Block>,
    #[serde(default)]
    tabs: Vec<Tab>,
}
#[derive(Deserialize)]
struct Tab {
    title: String,
    blocks: Vec<Block>,
}

#[derive(Deserialize)]
struct Block {
    #[serde(default)]
    heading: String,
    #[serde(flatten)]
    content: Content,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Content {
    Basic(Widget),
    Formula(math::Math),
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Widget {
    Text {
        text: String,
    },
    Notes {
        items: Vec<Section>,
    },
    List {
        items: Vec<Entry>,
    },
    Stats {
        items: Vec<Fact>,
    },
    Bars {
        items: Vec<Datum>,
        #[serde(default)]
        unit: String,
    },
    Line {
        items: Vec<Datum>,
        #[serde(default)]
        unit: String,
    },
    Flow {
        nodes: Vec<Node>,
        edges: Vec<[usize; 2]>,
    },
    Drawing {
        paths: Vec<Path>,
        labels: Vec<Caption>,
    },
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Flashcards {
        items: Vec<Flash>,
    },
    Quiz {
        questions: Vec<Question>,
    },
    Form {
        fields: Vec<Field>,
    },
}

#[derive(Deserialize)]
struct Section {
    title: String,
    notes: Vec<String>,
}
#[derive(Deserialize)]
struct Entry {
    title: String,
    detail: String,
}
#[derive(Deserialize)]
struct Fact {
    label: String,
    value: String,
}
#[derive(Deserialize)]
struct Datum {
    label: String,
    value: f64,
    #[serde(default)]
    color: String,
}
#[derive(Deserialize)]
struct Node {
    label: String,
    #[serde(default)]
    detail: String,
    #[serde(default)]
    color: String,
}
#[derive(Deserialize)]
struct Path {
    points: Vec<[f32; 2]>,
    #[serde(default)]
    color: String,
}
#[derive(Deserialize)]
struct Caption {
    x: f32,
    y: f32,
    text: String,
}
#[derive(Deserialize)]
struct Flash {
    front: String,
    back: String,
}
#[derive(Deserialize)]
struct Question {
    question: String,
    choices: Vec<String>,
    answer: usize,
    #[serde(default)]
    hint: String,
    #[serde(default)]
    explanation: String,
}
#[derive(Deserialize)]
struct Field {
    label: String,
    #[serde(default)]
    options: Vec<String>,
}

fn rgb(s: &str) -> Option<C> {
    let digits = s.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok().map(hex)
}
fn tint(s: &str, c: Colors) -> C {
    let Some(color) = rgb(s) else { return c.accent };
    // Preserve the hue of a requested color, adjusting low contrast shades.
    let mut out = color;
    for _ in 0..5 {
        let luminance = |color: C| {
            let rgba = egui::Rgba::from(color);
            0.2126 * rgba.r() + 0.7152 * rgba.g() + 0.0722 * rgba.b()
        };
        let bg = luminance(c.surface) + 0.05;
        let fg = luminance(out) + 0.05;
        if fg.max(bg) / fg.min(bg) >= 4.5 {
            break;
        }
        out = mix(out, c.text, 0.2);
    }
    out
}
fn valid_color(s: &str) -> bool {
    s.is_empty() || rgb(s).is_some()
}
fn short(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 240
}
fn count<T>(v: &[T], max: usize) -> bool {
    (1..=max).contains(&v.len())
}
fn point(x: f32) -> bool {
    (0.0..=100.).contains(&x)
}

impl Block {
    fn valid(&self) -> bool {
        if self.heading.len() > 240 {
            return false;
        }
        use Widget::*;
        let w = match &self.content {
            Content::Formula(m) => return m.valid(),
            Content::Basic(w) => w,
        };
        match w {
            Text { text } => !text.trim().is_empty(),
            Notes { items } => {
                count(items, 24) && items.iter().all(|v| short(&v.title) && count(&v.notes, 32))
            }
            List { items } => {
                count(items, 32)
                    && items
                        .iter()
                        .all(|v| short(&v.title) && !v.detail.is_empty())
            }
            Stats { items } => {
                count(items, 12) && items.iter().all(|v| short(&v.label) && short(&v.value))
            }
            Bars { items, unit } | Line { items, unit } => {
                count(items, 64)
                    && unit.len() <= 24
                    && items
                        .iter()
                        .all(|v| short(&v.label) && v.value.abs() <= 1e12 && valid_color(&v.color))
            }
            Flow { nodes, edges } => {
                count(nodes, 24)
                    && edges.len() <= 48
                    && nodes
                        .iter()
                        .all(|v| short(&v.label) && valid_color(&v.color))
                    && edges.iter().all(|[a, b]| a < b && *b < nodes.len())
            }
            Drawing { paths, labels } => {
                count(paths, 48)
                    && labels.len() <= 24
                    && paths.iter().all(|v| {
                        (2..=128).contains(&v.points.len())
                            && v.points.iter().flatten().copied().all(point)
                            && valid_color(&v.color)
                    })
                    && labels
                        .iter()
                        .all(|v| point(v.x) && point(v.y) && short(&v.text))
            }
            Table { columns, rows } => {
                count(columns, 8)
                    && count(rows, 48)
                    && columns.iter().all(|s| short(s))
                    && rows.iter().all(|r| r.len() == columns.len())
            }
            Flashcards { items } => {
                count(items, 40)
                    && items
                        .iter()
                        .all(|v| !v.front.trim().is_empty() && !v.back.trim().is_empty())
            }
            Quiz { questions } => {
                count(questions, 24)
                    && questions.iter().all(|q| {
                        !q.question.trim().is_empty()
                            && (2..=8).contains(&q.choices.len())
                            && q.answer < q.choices.len()
                            && q.choices.iter().all(|a| !a.trim().is_empty())
                    })
            }
            Form { fields } => {
                count(fields, 10)
                    && fields.iter().all(|f| {
                        short(&f.label)
                            && f.options.len() <= 30
                            && f.options.iter().all(|s| short(s))
                    })
            }
        }
    }

    fn render(&self, ui: &mut Ui, c: Colors, actions: &mut Actions) {
        if !self.heading.is_empty() {
            ui.label(RichText::new(&self.heading).font(medium(15.)).color(c.text));
        }
        use Widget::*;
        match &self.content {
            Content::Formula(m) => m.render(ui, c),
            Content::Basic(w) => match w {
                Text { text } => {
                    ui.add(egui::Label::new(formatted(text, None, c)).wrap());
                }
                Notes { items } => compact::sections(ui, c, items),
                List { items } => entries(ui, c, items, actions),
                Stats { items } => charts::stats(ui, c, items),
                Bars { items, unit } => charts::bars(ui, c, items, unit),
                Line { items, unit } => charts::plot(ui, c, items, unit),
                Flow { nodes, edges } => charts::flow(ui, c, nodes, edges),
                Drawing { paths, labels } => charts::drawing(ui, c, paths, labels),
                Table { columns, rows } => charts::table(ui, c, columns, rows),
                Flashcards { items } => study::flash(ui, c, items),
                Quiz { questions } => study::quiz(ui, c, questions),
                Form { fields } => study::form(ui, c, fields, actions),
            },
        }
    }
}

#[derive(Default)]
pub(super) struct Actions {
    pub copy: Option<String>,
    pub draft: Option<String>,
}

fn card_frame(c: Colors) -> Frame {
    Frame::new()
        .fill(c.surface)
        .stroke(Stroke::new(1., c.border))
        .inner_margin(14)
        .corner_radius(16)
}
fn parse(s: &str) -> Option<Card> {
    if s.len() > 32768 {
        return None;
    }
    let card: Card = serde_json::from_str(s).ok()?;
    if !short(&card.title)
        || card.subtitle.len() > 640
        || !valid_color(&card.color)
        || card.tabs.len() > 6
        || !card
            .tabs
            .iter()
            .all(|t| short(&t.title) && !t.blocks.is_empty())
    {
        return None;
    }
    let mut blocks = card
        .blocks
        .iter()
        .chain(card.tabs.iter().flat_map(|t| &t.blocks));
    if !(1..=24).contains(&blocks.clone().count()) || !blocks.all(Block::valid) {
        return None;
    }
    Some(card)
}

type Cache = VecDeque<(String, Option<Arc<Card>>)>;
fn cached(ui: &Ui, s: &str) -> Option<Arc<Card>> {
    if s.len() > 32768 {
        return None;
    }
    ui.data_mut(|data| {
        let cache = data.get_temp_mut_or_default::<Cache>(egui::Id::unique("card-json-v1"));
        if let Some((_, card)) = cache.iter().find(|(text, _)| text == s) {
            return card.clone();
        }
        let card = parse(s).map(Arc::new);
        if cache.len() >= 20 {
            cache.pop_front();
        }
        cache.push_back((s.to_owned(), card.clone()));
        card
    })
}

pub(super) fn render(ui: &mut Ui, mut c: Colors, s: &str, actions: &mut Actions) -> bool {
    let Some(card) = cached(ui, s) else {
        return false;
    };
    c.accent = tint(&card.color, c);
    c.on_accent = if c.accent.intensity() > 0.55 {
        hex(0x101010)
    } else {
        C::WHITE
    };
    c.border = mix(c.surface, c.accent, 0.22);
    card_frame(c).show(ui, |ui| {
        ui.visuals_mut().hyperlink_color = c.accent;
        ui.visuals_mut().selection.bg_fill = mix(c.surface, c.accent, 0.25);
        ui.set_min_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.;
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(28., 28.), Sense::hover());
            ui.painter()
                .rect_filled(r, 8, mix(c.surface, c.accent, 0.14));
            icon(ui, r, "\u{e865}", 17., c.accent);
            ui.add(
                egui::Label::new(RichText::new(&card.title).font(bold(18.)).color(c.text)).wrap(),
            );
        });
        if !card.subtitle.is_empty() {
            ui.label(RichText::new(&card.subtitle).color(c.muted).font(font(13.)));
        }
        let show = |ui: &mut Ui, blocks: &[Block], actions: &mut Actions| {
            for (i, b) in blocks.iter().enumerate() {
                if i > 0 {
                    ui.add_space(6.);
                }
                ui.push_id(i, |ui| b.render(ui, c, actions));
            }
        };
        ui.push_id("main", |ui| show(ui, &card.blocks, actions));
        if !card.tabs.is_empty() {
            let id = ui.make_persistent_id("card-tab");
            let mut selected = ui
                .data(|d| d.get_temp::<usize>(id))
                .unwrap_or(0)
                .min(card.tabs.len() - 1);
            if card.tabs.len() > 1 {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(5., 5.);
                    if card.tabs.len() >= 5 {
                        ui.spacing_mut().button_padding.x = 7.;
                    }
                    for (i, t) in card.tabs.iter().enumerate() {
                        let active = i == selected;
                        let label = RichText::new(&t.title)
                            .font(medium(if card.tabs.len() >= 5 { 13. } else { 14. }))
                            .color(if active { c.on_accent } else { c.text });
                        if ui
                            .add(
                                egui::Button::new(label)
                                    .fill(if active {
                                        c.accent
                                    } else {
                                        mix(c.surface, c.text, 0.055)
                                    })
                                    .corner_radius(12)
                                    .min_size(vec2(38., 36.))
                                    .wrap(),
                            )
                            .clicked()
                        {
                            selected = i;
                        }
                    }
                });
            } else {
                ui.label(
                    RichText::new(&card.tabs[0].title)
                        .font(bold(16.))
                        .color(c.accent),
                );
            }
            ui.data_mut(|d| d.insert_temp(id, selected));
            ui.push_id(("tab", selected), |ui| {
                show(ui, &card.tabs[selected].blocks, actions)
            });
        }
    });
    true
}

fn chip(ui: &mut Ui, c: Colors, label: &str, selected: bool) -> bool {
    let fg = if selected { c.accent } else { c.text };
    ui.add(
        egui::Button::new(RichText::new(label).font(medium(14.)).color(fg))
            .fill(if selected {
                mix(c.surface, c.accent, 0.14)
            } else {
                c.glass
            })
            .stroke(Stroke::NONE)
            .min_size(vec2(38., 36.))
            .corner_radius(14)
            .wrap(),
    )
    .clicked()
}

fn entries(ui: &mut Ui, c: Colors, items: &[Entry], actions: &mut Actions) {
    for (i, v) in items.iter().enumerate() {
        ui.push_id(i, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
            let id = ui.make_persistent_id("detail");
            let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
            let mut main = r;
            main.max.x -= 44.;
            if button(
                ui,
                main,
                &v.title,
                if open { c.glass } else { C::TRANSPARENT },
                C::TRANSPARENT,
                10,
            )
            .clicked()
            {
                open = !open;
                ui.data_mut(|d| d.insert_temp(id, open));
            }
            let (g, txt) = main.split_left_right_at_x(main.left() + 32.);
            icon(
                ui,
                g,
                if open { "\u{e5cf}" } else { "\u{e5cc}" },
                18.,
                c.accent,
            );
            line(ui, txt, &v.title, medium(15.), c.text);
            if icon_button(
                ui,
                Rect::from_center_size(r.right_center() - vec2(20., 0.), Vec2::splat(36.)),
                "Copy detail",
                "\u{e14d}",
                c.muted,
                C::TRANSPARENT,
                C::TRANSPARENT,
            )
            .clicked()
            {
                actions.copy = Some(v.detail.clone());
            }
            if open {
                ui.add(egui::Label::new(&v.detail).wrap().selectable(true));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_views_only() {
        for block in [
            json!({"type":"shell","command":"do not run"}),
            json!({"type":"text","text":"test","onclick":"unsafe"}),
            json!({"type":"quiz","questions":[{"question":"Test","choices":["a","b"],"answer":2}]}),
            json!({"type":"flow","nodes":[{"label":"one"}],"edges":[[0,1]]}),
            json!({"type":"flow","nodes":[{"label":"one"}],"edges":[[0,0]]}),
            json!({"type":"table","columns":["x","y"],"rows":[["missing"]]}),
            json!({"type":"bars","items":[{"label":"red","value":1,"color":"#🔥11"}]}),
            json!({"type":"drawing","paths":[{"points":[[0,0],[120,0]]}],"labels":[]}),
        ] {
            let s = json!({"title":"Invalid","blocks":[block]}).to_string();
            assert!(parse(&s).is_none(), "{s}");
        }
        assert!(
            parse(
                &json!({"title":"Test","blocks":[{"type":"text","text":"x".repeat(32768)}]})
                    .to_string()
            )
            .is_none()
        );
        assert!(
            parse(
                &json!({"title":"Test","blocks":vec![json!({"type":"text","text":"a"});25]})
                    .to_string()
            )
            .is_none()
        );
        assert_eq!(rgb("#8B5Cf6"), Some(hex(0x8b5cf6)));
    }
}
