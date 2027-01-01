use super::*;

pub(super) fn flash(ui: &mut Ui, c: Colors, items: &[Flash]) {
    let id = ui.make_persistent_id("flash");
    let (mut i, mut back) = ui
        .data(|d| d.get_temp::<(usize, bool)>(id))
        .unwrap_or_default();
    i = i.min(items.len() - 1);
    let side = if back {
        &items[i].back
    } else {
        &items[i].front
    };
    ui.label(
        RichText::new(format!(
            "{} of {} · {}",
            i + 1,
            items.len(),
            if back { "Answer" } else { "Question" }
        ))
        .color(c.muted),
    );
    if ui
        .add(
            egui::Button::new(RichText::new(side).font(medium(17.)).color(c.text))
                .fill(mix(c.surface, c.accent, 0.1))
                .corner_radius(12)
                .min_size(vec2(ui.available_width(), 96.))
                .wrap(),
        )
        .clicked()
    {
        back = !back;
    }
    ui.horizontal_wrapped(|ui| {
        if chip(ui, c, "Previous", false) {
            i = (i + items.len() - 1) % items.len();
            back = false;
        }
        if chip(ui, c, "Flip", true) {
            back = !back;
        }
        if chip(ui, c, "Next", false) {
            i = (i + 1) % items.len();
            back = false;
        }
    });
    ui.data_mut(|d| d.insert_temp(id, (i, back)));
}

#[derive(Default, Clone)]
struct Attempt {
    i: usize,
    answers: Vec<Option<usize>>,
    hint: bool,
}
impl Attempt {
    fn score(&self, qs: &[Question]) -> usize {
        self.answers
            .iter()
            .zip(qs)
            .filter(|(a, q)| **a == Some(q.answer))
            .count()
    }
}
pub(super) fn quiz(ui: &mut Ui, c: Colors, questions: &[Question]) {
    let id = ui.make_persistent_id("attempt");
    let mut s = ui.data(|d| d.get_temp::<Attempt>(id)).unwrap_or_default();
    s.answers.resize(questions.len(), None);
    let len = questions.len();
    if s.i >= len {
        let n = s.score(questions);
        ui.label(
            RichText::new(format!("Score   {n} / {len}"))
                .font(bold(22.))
                .color(c.accent),
        );
        ui.add(
            egui::ProgressBar::new(n as f32 / len as f32)
                .fill(c.accent)
                .desired_height(6.),
        );
        ui.horizontal_wrapped(|ui| {
            if chip(ui, c, "Review", false) {
                s.i = 0;
            }
            if chip(ui, c, "Try again", true) {
                s = Attempt::default();
            }
        });
    } else {
        let i = s.i;
        let q = &questions[i];
        ui.label(RichText::new(format!("Question {} of {len}", i + 1)).color(c.muted));
        ui.label(RichText::new(&q.question).font(medium(16.)));
        let answer = &mut s.answers[i];
        for (j, opt) in q.choices.iter().enumerate() {
            let selected = *answer == Some(j);
            let mark = if answer.is_some() && j == q.answer {
                "Correct  ·  "
            } else if selected {
                "Your answer  ·  "
            } else {
                ""
            };
            let color = if answer.is_some() && j == q.answer {
                c.accent
            } else if selected {
                c.error
            } else {
                c.text
            };
            let item = egui::Button::new(
                RichText::new(format!("{}    {mark}{opt}", (b'A' + j as u8) as char))
                    .color(color)
                    .font(font(15.)),
            )
            .fill(if selected {
                mix(c.surface, color, 0.1)
            } else {
                c.glass
            })
            .corner_radius(11)
            .stroke(Stroke::NONE)
            .min_size(vec2(ui.available_width(), 42.))
            .wrap();
            if ui.add(item).clicked() && answer.is_none() {
                *answer = Some(j);
            }
        }
        if answer.is_some() && !q.explanation.is_empty() {
            ui.label(&q.explanation);
        } else if answer.is_none() && s.hint {
            ui.label(&q.hint);
        }
        ui.horizontal_wrapped(|ui| {
            if i > 0 && chip(ui, c, "Back", false) {
                s.i -= 1;
                s.hint = false;
            }
            if answer.is_none() && !q.hint.is_empty() && chip(ui, c, "Hint", false) {
                s.hint = !s.hint;
            }
            if answer.is_some() && chip(ui, c, if i + 1 == len { "Results" } else { "Next" }, true)
            {
                s.i += 1;
                s.hint = false;
            }
        });
    }
    ui.data_mut(|d| d.insert_temp(id, s));
}

pub(super) fn form(ui: &mut Ui, c: Colors, fields: &[Field], actions: &mut Actions) {
    let id = ui.make_persistent_id("answers");
    let mut answers = ui
        .data(|d| d.get_temp::<Vec<String>>(id))
        .unwrap_or_default();
    answers.resize(fields.len(), String::new());
    for (i, (field, value)) in fields.iter().zip(&mut answers).enumerate() {
        ui.push_id(i, |ui| {
            ui.label(RichText::new(&field.label).font(medium(14.)).color(c.text));
            if field.options.is_empty() {
                ui.add(
                    TextEdit::multiline(value)
                        .hint_text("Your answer")
                        .desired_width(f32::INFINITY)
                        .desired_rows(3)
                        .char_limit(1200),
                );
            } else {
                ui.horizontal_wrapped(|ui| {
                    for opt in &field.options {
                        if chip(ui, c, opt, value == opt) {
                            value.clone_from(opt);
                        }
                    }
                });
            }
        });
    }
    if answers.iter().all(|a| !a.trim().is_empty()) && chip(ui, c, "Review in draft", true) {
        let mut draft = "My response for review".to_string();
        for (f, v) in fields.iter().zip(&answers) {
            draft.push_str(&format!("\n{} — {}", f.label, v));
        }
        actions.draft = Some(draft);
    }
    ui.data_mut(|d| d.insert_temp(id, answers));
}
