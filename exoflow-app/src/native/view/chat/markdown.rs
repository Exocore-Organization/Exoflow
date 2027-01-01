use super::*;

#[derive(Debug, PartialEq)]
enum Block<'a> {
    Prose(&'a str),
    Code { language: &'a str, source: &'a str },
}

// Keep the original source range, including indentation and line endings. A
// streaming reply may end inside a fence, so the final block can still grow.
fn blocks<'a>(s: &'a str, mut visit: impl FnMut(Block<'a>)) {
    let mut fence: Option<(&str, &str)> = None;
    let mut start = 0;
    let mut offset = 0;
    for row in s.split_inclusive('\n') {
        let end = offset + row.len();
        let line = row.trim();
        if let Some((marker, language)) = fence {
            if let Some(rest) = line.strip_prefix(marker)
                && rest.bytes().all(|b| b == marker.as_bytes()[0])
            {
                visit(Block::Code {
                    language,
                    source: &s[start..offset],
                });
                fence = None;
                start = end;
            }
        } else if let Some(ch @ ('`' | '~')) = line.chars().next() {
            let info = line.trim_start_matches(ch);
            let n = line.len() - info.len();
            if n >= 3 && !(ch == '`' && info.contains(ch)) {
                let prose = s[start..offset].trim_end_matches(['\n', '\r']);
                if !prose.is_empty() {
                    visit(Block::Prose(prose));
                }
                let language = info.split_whitespace().next().unwrap_or("text");
                fence = Some((&line[..n], language));
                start = end;
            }
        }
        offset = end;
    }
    if let Some((_, language)) = fence {
        visit(Block::Code {
            language,
            source: &s[start..],
        });
    } else if start < s.len() {
        visit(Block::Prose(&s[start..]));
    }
}

// Recognize standalone display equations outside code fences. Keep inline
// dollar amounts, missing delimiters and long expressions as ordinary prose.
fn prose_blocks<'a>(s: &'a str, mut visit: impl FnMut(Block<'a>)) {
    let mut cursor = 0;
    let mut plain = 0;
    while cursor < s.len() {
        let row = s[cursor..].split_inclusive('\n').next().unwrap();
        let start = cursor;
        cursor += row.len();
        let line = row.trim();
        let Some((open, close)) = [("$$", "$$"), (r"\[", r"\]")]
            .into_iter()
            .find(|(open, _)| line.starts_with(open))
        else {
            continue;
        };
        let body = &s[start + row.len() - row.trim_start().len() + open.len()..];
        let Some(end) = body[..body.floor_char_boundary(1026)].find(close) else {
            continue;
        };
        let rest = &body[end + close.len()..];
        if !rest
            .split('\n')
            .next()
            .unwrap_or_default()
            .trim()
            .is_empty()
            || body[..end].trim().is_empty()
        {
            continue;
        }
        let before = s[plain..start].trim_end_matches(['\n', '\r']);
        if !before.is_empty() {
            visit(Block::Prose(before));
        }
        visit(Block::Code {
            language: "math",
            source: body[..end].trim(),
        });
        cursor = s.len() - rest.len() + rest.split_inclusive('\n').next().unwrap_or_default().len();
        plain = cursor;
    }
    if plain < s.len() {
        visit(Block::Prose(&s[plain..]));
    }
}

fn paragraph(ui: &mut Ui, c: Colors, s: &str) {
    if !s.is_empty() {
        ui.add(
            egui::Label::new(formatted(s, None, c))
                .selectable(true)
                .wrap(),
        );
    }
}

// Keep provider Markdown intact for copy, saving and context. Review marks are
// local reading aids. They never represent agent task completion.
fn outline(ui: &mut Ui, c: Colors, prose: &str) {
    let mut start = 0;
    let mut offset = 0;
    let mut lines = prose.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        let first = offset;
        offset += line.len();
        if syntax::list_marker(line).is_none() {
            continue;
        }
        let mut count = 1;
        while let Some(item) = lines.next_if(|line| syntax::list_marker(line).is_some()) {
            offset += item.len();
            count += 1;
        }
        if !(3..=64).contains(&count) {
            continue;
        }
        paragraph(ui, c, prose[start..first].trim_end_matches('\n'));
        let list = &prose[first..offset];
        let id = ui.make_persistent_id(("review", first, list));
        let (mut open, mut checks) = ui
            .data(|data| data.get_temp::<(bool, u64)>(id))
            .unwrap_or((true, 0));
        Frame::new()
            .fill(c.surface)
            .inner_margin(12)
            .corner_radius(15)
            .stroke(Stroke::new(1., c.border))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{} of {count} reviewed", checks.count_ones()))
                            .font(medium(14.))
                            .color(c.muted),
                    );
                    if ui
                        .button(if open { "Hide list" } else { "Show list" })
                        .clicked()
                    {
                        open = !open;
                    }
                    if checks != 0 && ui.button("Reset").clicked() {
                        checks = 0;
                    }
                });
                if open {
                    ui.separator();
                    ui.spacing_mut().interact_size.y = 32.;
                    for (i, item) in list.lines().enumerate() {
                        let mask = 1u64 << i;
                        let mut seen = checks & mask != 0;
                        let job = formatted(item, None, c);
                        ui.horizontal(|ui| {
                            ui.set_min_height(32.);
                            let tick = ui.checkbox(&mut seen, "").on_hover_text("Mark as reviewed");
                            let label = ui.add(
                                egui::Label::new(job)
                                    .wrap()
                                    .selectable(false)
                                    .sense(Sense::click()),
                            );
                            if tick.changed() || label.clicked() {
                                checks ^= mask;
                            }
                        });
                    }
                }
            });
        ui.data_mut(|data| data.insert_temp(id, (open, checks)));
        start = offset;
    }
    paragraph(
        ui,
        c,
        if start == 0 {
            prose
        } else {
            prose[start..].trim_start_matches('\n')
        },
    );
}

// A plain Markdown lesson can still be explored section by section. Only
// split complete prose blocks so a code sample or formula stays in place.
fn sections(ui: &mut Ui, c: Colors, prose: &str) {
    let mut headers = Vec::new();
    let mut offset = 0;
    for line in prose.split_inclusive('\n') {
        if let Some(title) = line
            .strip_prefix("## ")
            .or_else(|| line.strip_prefix("### "))
            && !title.trim().is_empty()
        {
            headers.push((offset, offset + line.len(), title.trim()));
            if headers.len() > 32 {
                break;
            }
        }
        offset += line.len();
    }
    if !(2..=32).contains(&headers.len()) {
        return outline(ui, c, prose);
    }
    outline(ui, c, prose[..headers[0].0].trim_end());
    for (i, &(start, body, title)) in headers.iter().enumerate() {
        let end = headers.get(i + 1).map_or(prose.len(), |h| h.0);
        let content = prose[body..end].trim_matches(['\n', '\r']);
        if content.trim().is_empty() {
            paragraph(ui, c, prose[start..body].trim_end());
            continue;
        }
        egui::CollapsingHeader::new(formatted(&format!("## {title}"), None, c))
            .id_salt(("section", i, title))
            .default_open(true)
            .show(ui, |ui| outline(ui, c, content));
    }
}

fn code_block(ui: &mut Ui, c: Colors, language: &str, source: &str, notice: &mut String) {
    Frame::new()
        .fill(c.base)
        .stroke(Stroke::new(1., c.border))
        .corner_radius(14)
        .inner_margin(10)
        .show(ui, |ui| {
            let width = ui.available_width();
            let (r, _) = ui.allocate_exact_size(vec2(width, 36.), Sense::hover());
            let small = width < 155.;
            let mut copy = r;
            copy.min.x = (r.right() - if small { 36. } else { 92. }).max(r.left());
            let mut title = r;
            title.max.x = copy.left() - 6.;
            if title.is_positive() {
                line(ui, title, language, medium(13.), c.muted);
            }
            let clicked = if small {
                icon_button(
                    ui,
                    copy,
                    "Copy code",
                    "\u{e14d}",
                    c.text,
                    c.glass,
                    C::TRANSPARENT,
                )
                .clicked()
            } else {
                let resp = button(ui, copy, "Copy code", c.glass, C::TRANSPARENT, 12);
                center_text(ui, copy, "Copy code", medium(13.), c.text);
                resp.clicked()
            };
            if clicked {
                copy_text(ui, source, "Code", notice);
            }
            ui.separator();
            let display = source.strip_suffix('\n').unwrap_or(source);
            ui.add(
                egui::Label::new(formatted(display, Some(language), c))
                    .selectable(true)
                    .wrap(),
            );
        });
}

// Nested card data stays inert. A note may contain Markdown examples, and
// every code sample keeps its own copy button.
pub(in crate::native::view) fn note(ui: &mut Ui, c: Colors, body: &str) {
    let mut index = 0;
    let mut notice = String::new();
    blocks(body, |block| {
        ui.push_id(index, |ui| match block {
            Block::Prose(s) => paragraph(ui, c, s),
            Block::Code { language, source } => code_block(ui, c, language, source, &mut notice),
        });
        index += 1;
    });
    if !notice.is_empty() {
        ui.label(notice);
    }
}

pub(in crate::native::view) fn render(
    ui: &mut Ui,
    c: Colors,
    s: &str,
    notice: &mut String,
    actions: &mut cards::Actions,
    streaming: bool,
) {
    let mut index = 0;
    let mut render_block = |block: Block<'_>| match block {
        Block::Prose(prose) => {
            if streaming {
                paragraph(ui, c, prose);
            } else {
                ui.push_id(("prose", index), |ui| sections(ui, c, prose));
            }
            index += 1;
        }
        Block::Code { language, source } => {
            ui.push_id(("code", index), |ui| {
                if language.eq_ignore_ascii_case("exoflow") {
                    if streaming {
                        ui.label(RichText::new("Preparing interactive view…").color(c.muted));
                        return;
                    }
                    if ui
                        .push_id(source, |ui| cards::render(ui, c, source, actions))
                        .inner
                    {
                        return;
                    }
                    ui.label(RichText::new("Unsupported card · showing source").color(c.muted));
                }
                if matches!(language, "latex" | "math")
                    && source.len() <= 1024
                    && !source.trim().is_empty()
                {
                    cards::equation(ui, c, source.trim());
                    return;
                }
                code_block(ui, c, language, source, notice);
            });
            index += 1;
        }
    };
    blocks(s, |block| match block {
        Block::Prose(prose) if !streaming => prose_blocks(prose, &mut render_block),
        _ => render_block(block),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_math_leaves_inline_currency_and_unclosed_text_untouched() {
        let mut blocks = Vec::new();
        prose_blocks(
            "Cost $2\n  $$a²$$\n\\[\nx+y\n\\]\nAfter\n$$unfinished",
            |b| blocks.push(b),
        );
        assert_eq!(
            blocks,
            [
                Block::Prose("Cost $2"),
                Block::Code {
                    language: "math",
                    source: "a²"
                },
                Block::Code {
                    language: "math",
                    source: "x+y"
                },
                Block::Prose("After\n$$unfinished")
            ]
        );
    }

    #[test]
    fn fenced_blocks_preserve_verbatim_copy_and_surrounding_prose() {
        let mut actual = Vec::new();
        blocks(
            "Demo\n  ````rust example\r\n  🎉\r\n```\r\n````\n~~~\nabc\n~~~~\nDone",
            |b| actual.push(b),
        );
        assert_eq!(
            actual,
            [
                Block::Prose("Demo"),
                Block::Code {
                    language: "rust",
                    source: "  🎉\r\n```\r\n"
                },
                Block::Code {
                    language: "text",
                    source: "abc\n"
                },
                Block::Prose("Done")
            ]
        );
    }

    #[test]
    fn partial_stream_does_not_drop_code_or_mistake_inline_content_for_fences() {
        let mut actual = Vec::new();
        blocks("See `x`\n```js\n  let n = 'x';\n```more", |b| {
            actual.push(b)
        });
        assert_eq!(
            actual,
            [
                Block::Prose("See `x`"),
                Block::Code {
                    language: "js",
                    source: "  let n = 'x';\n```more"
                }
            ]
        );
    }
}
