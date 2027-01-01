//! Bounded, display-only syntax for Markdown and terminal previews.
use super::*;

#[derive(Clone, Copy)]
struct Palette {
    keyword: C,
    value: C,
    literal: C,
    comment: C,
    added: C,
}

// Append-only. The pre-existing app preferences use 0 through 4 for
// Match accent, Dracula, Solarized, GitHub and Mono respectively.
const FIRST: u64 = 5;
struct Scheme {
    slug: &'static str,
    title: &'static str,
    colors: [u32; 4],
}

const fn scheme(slug: &'static str, title: &'static str, colors: [u32; 4]) -> Scheme {
    Scheme {
        slug,
        title,
        colors,
    }
}

#[rustfmt::skip]
const SCHEMES: &[Scheme] = &[
    scheme("exocore","Exocore",[0x00e676,0x86efac,0xffcc70,0x91b39f]),
    scheme("ansi-dark","ANSI Dark",[0x5fd7ff,0xd787ff,0xffd75f,0x8a8a8a]),
    scheme("atom-one-dark","Atom One Dark",[0xc678dd,0xd19a66,0x98c379,0x737b8c]),
    scheme("ayu-dark","Ayu Dark",[0xff8f40,0xd2a6ff,0xaad94c,0x707a85]),
    scheme("default-dark","Default Dark",[0x569cd6,0xb5cea8,0xce9178,0x6a9955]),
    scheme("dracula-dark","Dracula Dark",[0xff79c6,0xbd93f9,0xf1fa8c,0x919ed8]),
    scheme("github-dark","GitHub Dark",[0xff7b72,0x79c0ff,0xa5d6ff,0x8b949e]),
    scheme("holiday-dark","Holiday Dark",[0x7dd3fc,0x86efac,0xfde047,0x94a3b8]),
    scheme("shades-of-purple-dark","Shades of Purple",[0xfad000,0xb362ff,0xa5ff90,0xb99be1]),
    scheme("solarized-dark","Solarized Dark",[0x859900,0x268bd2,0x2aa198,0x839496]),
    scheme("tokyo-night-dark","Tokyo Night",[0xbb9af7,0xff9e64,0x9ece6a,0x7783ad]),
    scheme("night-owl-dark","Night Owl",[0xc792ea,0xf78c6c,0xecc48d,0x819898]),
    scheme("monokai-dark","Monokai",[0xf92672,0xae81ff,0xe6db74,0x898978]),
    scheme("nord-dark","Nord",[0x81a1c1,0xb48ead,0xa3be8c,0x77849c]),
    scheme("catppuccin-mocha","Catppuccin Mocha",[0xcba6f7,0xfab387,0xa6e3a1,0x7f849c]),
    scheme("gruvbox-dark","Gruvbox",[0xfb4934,0xd3869b,0xb8bb26,0x928374]),
    scheme("material-dark","Material Dark",[0x82aaff,0xf78c6c,0xc3e88d,0x7794a3]),
    scheme("rose-pine-dark","Rosé Pine",[0xeb6f92,0xc4a7e7,0xf6c177,0x908caa]),
    scheme("kanagawa-dark","Kanagawa",[0x957fb8,0xd27e99,0x98bb6c,0x938f84]),
    scheme("ansi-light","ANSI Light",[0x005f87,0x87005f,0x00875f,0x6c6c6c]),
    scheme("ayu-light","Ayu Light",[0xfa8532,0xa37acc,0x86b300,0x79848e]),
    scheme("github","GitHub Light",[0xcf222e,0x0550ae,0x0a3069,0x57606a]),
    scheme("solarized-light","Solarized Light",[0x859900,0xd33682,0x268bd2,0x657b83]),
    scheme("quiet-light","Quiet Light",[0x006ab1,0x986801,0x008000,0x767676]),
];

pub(super) fn name(id: u64) -> &'static str {
    match id {
        1 => "Dracula",
        2 => "Solarized",
        3 => "GitHub",
        4 => "Mono",
        _ => lookup(id).map_or("Match accent", |s| s.title),
    }
}

fn lookup(id: u64) -> Option<&'static Scheme> {
    SCHEMES.get(usize::try_from(id.checked_sub(FIRST)?).ok()?)
}

fn names_for_terminal(items: &[Value]) -> Vec<(&str, Option<u64>)> {
    items
        .iter()
        .map(|item| {
            let slug = item.as_str().unwrap_or_default();
            match SCHEMES.iter().position(|s| s.slug == slug) {
                Some(i) => (SCHEMES[i].title, Some(FIRST + i as u64)),
                None => (slug, None),
            }
        })
        .collect()
}

pub(super) fn picker(app: &mut Native, ui: &mut Ui, c: Colors) {
    let choices: Vec<_> = (FIRST..FIRST + SCHEMES.len() as u64)
        .chain(0..FIRST)
        .map(|id| (name(id), Some(id)))
        .collect();
    let current = app.view.syntax_draft.unwrap_or(c.syntax);
    let mut index = choices
        .iter()
        .position(|v| v.1 == Some(current))
        .unwrap_or(0);
    let apply = choose(ui, c, &choices, &mut index, "Apply syntax");
    let Some(choice) = choices[index].1 else {
        return;
    };
    app.view.syntax_draft = Some(choice);
    if apply && app.view.save_syntax(ui, choice) {
        app.view.syntax_draft = None;
        app.view.page = Page::Chat;
    }
}

pub(super) fn terminal_picker(
    ui: &mut Ui,
    c: Colors,
    items: &[Value],
    selected: &mut usize,
) -> bool {
    choose(
        ui,
        c,
        &names_for_terminal(items),
        selected,
        "Apply to terminal",
    )
}

// A row click changes only the local selection. Keep the sample and the
// confirmation outside the scrolling list, even with the keyboard visible.
fn choose(
    ui: &mut Ui,
    c: Colors,
    items: &[(&str, Option<u64>)],
    selected: &mut usize,
    action: &str,
) -> bool {
    if items.is_empty() {
        return false;
    }
    *selected = (*selected).min(items.len() - 1);
    let mut moved = false;
    for (key, step) in [
        (egui::Key::ArrowUp, items.len() - 1),
        (egui::Key::ArrowDown, 1),
    ] {
        if ui.is_enabled() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
            *selected = (*selected + step) % items.len();
            moved = true;
        }
    }
    let bounds = ui.available_rect_before_wrap();
    let height = bounds.height();
    if height < 60. {
        return false;
    }
    let footer = section(bounds, height - 48., 40.);
    let (fill, ink) = if c.modern {
        (c.accent, c.on_accent)
    } else {
        (c.text, c.base)
    };
    let confirm = button(ui, footer, action, fill, C::TRANSPARENT, 20);
    center_text(ui, footer, action, medium(14.), ink);
    let sample_height = (height - 105.).clamp(0., 118.);
    let list = Rect::from_min_max(
        bounds.min + vec2(0., sample_height),
        footer.right_top() - vec2(0., 6.),
    );
    let mut list = child(ui, list, "scheme-list");
    list.spacing_mut().item_spacing.y = 2.;
    ScrollArea::vertical()
        .id_salt("syntax-choices")
        .auto_shrink([false, false])
        .show(&mut list, |ui| {
            for (index, &(title, scheme)) in items.iter().enumerate() {
                let (rect, row) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::click());
                row.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), title)
                });
                if row.clicked() {
                    *selected = index;
                }
                let active = index == *selected;
                if moved && active {
                    row.scroll_to_me(Some(Align::Center));
                }
                if active || row.hovered() || row.has_focus() {
                    ui.painter().rect_filled(
                        rect,
                        13,
                        if active {
                            mix(c.glass, c.accent, 0.18)
                        } else {
                            c.glass
                        },
                    );
                }
                let mut label = rect.shrink2(vec2(12., 0.));
                if let Some(id) = scheme {
                    let p = Colors { syntax: id, ..c }.palette();
                    let colors = if id == 4 {
                        [c.text, c.muted, c.text]
                    } else {
                        [p.keyword, p.value, p.literal]
                    };
                    for (i, col) in colors.into_iter().enumerate() {
                        ui.painter().circle_filled(
                            label.left_center() + vec2(i as f32 * 9. + 4., 0.),
                            3.5,
                            col,
                        );
                    }
                    label.min.x += 36.;
                }
                label.max.x -= 22.;
                line(
                    ui,
                    label,
                    title,
                    if active { medium(14.) } else { font(14.) },
                    c.text,
                );
                if active {
                    icon(
                        ui,
                        Rect::from_center_size(
                            rect.right_center() - vec2(20., 0.),
                            Vec2::splat(20.),
                        ),
                        "\u{e5ca}",
                        18.,
                        c.accent,
                    );
                }
                row.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
        });
    if sample_height >= 28. {
        let sample = section(bounds, 0., sample_height - 6.);
        ui.painter().rect_filled(sample, 16, c.glass);
        let mut preview = child(ui, sample.shrink2(vec2(12., 6.)), "sample");
        let (title, id) = items[*selected];
        if let Some(id) = id {
            let style = Colors {
                syntax: id,
                base: c.glass,
                size: 14.,
                ..c
            };
            let source = if sample_height < 89. {
                "let name = \"Kitsu\";\nlet count = 3;".to_owned()
            } else {
                format!(
                    "// {title} · Rust\nfn main() {{\n    let count = 3;\n    println!(\"Fox {{count}}\");\n}}"
                )
            };
            ScrollArea::vertical()
                .id_salt("code")
                .show(&mut preview, |ui| {
                    ui.add(egui::Label::new(formatted(&source, Some("rust"), style)).wrap());
                });
        } else {
            preview.label(format!("{title} · Custom terminal theme"));
        }
    }
    confirm.clicked()
}

impl Colors {
    fn palette(self) -> Palette {
        let (keyword, value, literal, comment) = match self.syntax {
            1 => (hex(0xff79c6), hex(0xbd93f9), hex(0xf1fa8c), hex(0x9aa6df)),
            2 => (hex(0x85a212), hex(0x44a4d3), hex(0x2aa198), hex(0x8faabb)),
            3 => (hex(0xff7b72), hex(0x79c0ff), hex(0xa5d6ff), hex(0x8b949e)),
            _ => {
                if let Some(s) = lookup(self.syntax) {
                    let [k, v, l, m] = s.colors.map(hex);
                    (k, v, l, m)
                } else {
                    (self.accent, hex(0x79c0ff), hex(0xe0b273), self.muted)
                }
            }
        };
        let tone = |color: C| {
            if self.dark && color.intensity() < 0.36 || !self.dark && color.intensity() > 0.48 {
                mix(color, self.text, 0.46)
            } else {
                color
            }
        };
        Palette {
            keyword: tone(keyword),
            value: tone(value),
            literal: tone(literal),
            comment: tone(comment),
            added: tone(hex(0x61dca3)),
        }
    }
}

fn code(job: &mut egui::text::LayoutJob, mut s: &str, language: &str, c: Colors) {
    let p = c.palette();
    let mono = FontId::monospace((c.size - 1.).max(12.));
    let mut span = |v: &str, color| {
        let mut format = egui::TextFormat::simple(mono.clone(), color);
        format.background = c.base;
        job.append(v, 0., format);
    };
    if c.syntax == 4 || s.len() > 4096 || matches!(language, "text" | "txt" | "plaintext" | "") {
        span(s, c.text);
        return;
    }
    if matches!(language, "diff" | "patch") {
        span(
            s,
            match s.as_bytes().first() {
                Some(b'+') => p.added,
                Some(b'-') => c.error,
                _ => c.muted,
            },
        );
        return;
    }
    let shell = matches!(language, "shell" | "bash" | "sh" | "zsh");
    let mut executable = shell;
    while let Some(first) = s.chars().next() {
        let mut n = first.len_utf8();
        let color = if s.starts_with("//")
            || (s.starts_with('#')
                && (shell || matches!(language, "py" | "python" | "toml" | "yaml" | "yml")))
        {
            span(s, p.comment);
            break;
        } else if matches!(first, '"' | '\'' | '`') {
            let mut escaped = false;
            for ch in s[n..].chars() {
                n += ch.len_utf8();
                if !escaped && ch == first {
                    break;
                }
                escaped = !escaped && ch == '\\';
            }
            p.literal
        } else if first.is_alphanumeric() || matches!(first, '_' | '-') {
            let end = s
                .find(|ch: char| !ch.is_alphanumeric() && !matches!(ch, '_' | '-'))
                .unwrap_or(s.len());
            n = end;
            let word = &s[..n];
            if matches!(
                word,
                "as" | "async"
                    | "await"
                    | "break"
                    | "case"
                    | "const"
                    | "class"
                    | "def"
                    | "do"
                    | "else"
                    | "enum"
                    | "export"
                    | "fn"
                    | "for"
                    | "from"
                    | "if"
                    | "impl"
                    | "import"
                    | "in"
                    | "let"
                    | "match"
                    | "mut"
                    | "pub"
                    | "return"
                    | "self"
                    | "struct"
                    | "use"
                    | "var"
                    | "while"
            ) || executable
            {
                executable = false;
                p.keyword
            } else if first.is_ascii_digit()
                || matches!(word, "true" | "false" | "null" | "None" | "Some")
                || shell && first == '-'
            {
                p.value
            } else {
                c.text
            }
        } else if matches!(first, '$' | '|' | ';' | '=' | '&' | '<' | '>') {
            if shell && matches!(first, ';' | '|' | '&') {
                executable = true;
            }
            p.keyword
        } else if first.is_whitespace() {
            n = s.find(|ch: char| !ch.is_whitespace()).unwrap_or(s.len());
            c.text
        } else {
            c.text
        };
        span(&s[..n], color);
        s = &s[n..];
    }
}

pub(super) fn list_marker(line: &str) -> Option<&str> {
    let item = line.trim_start();
    let n = item.bytes().take_while(u8::is_ascii_digit).count();
    let len = if ["- ", "+ ", "* ", "• "]
        .iter()
        .any(|prefix| item.starts_with(prefix))
    {
        item.chars().next()?.len_utf8() + 1
    } else if (1..=4).contains(&n) && (item[n..].starts_with(". ") || item[n..].starts_with(") ")) {
        n + 2
    } else {
        return None;
    };
    (!item[len..].trim().is_empty()).then_some(&line[..line.len() - item.len() + len])
}

fn inline(job: &mut egui::text::LayoutJob, mut s: &str, c: Colors) {
    let heading = s.starts_with('#') && s.trim_start_matches('#').starts_with(' ');
    if heading {
        s = s.trim_start_matches('#').trim_start();
    }
    let heading = heading || (s.len() <= 90 && s.ends_with(':'));
    let highlight = if c.modern {
        c.accent
    } else if c.dark {
        hex(0xaacaff)
    } else {
        hex(0x244e91)
    };
    let body = if heading {
        bold(c.size + 2.)
    } else {
        font(c.size)
    };
    let ink = if heading { highlight } else { c.text };
    if let Some(mark) = list_marker(s) {
        job.append(mark, 0., egui::TextFormat::simple(bold(c.size), highlight));
        s = &s[mark.len()..];
    }
    while !s.is_empty() {
        let start = if s.len() > 4096 {
            s.len()
        } else {
            s.find(['`', '*']).unwrap_or(s.len())
        };
        if start != 0 {
            job.append(&s[..start], 0., egui::TextFormat::simple(body.clone(), ink));
            s = &s[start..];
            continue;
        }
        let mark = if s.starts_with('`') {
            "`"
        } else if s.starts_with("**") {
            "**"
        } else {
            "*"
        };
        let rest = &s[mark.len()..];
        let Some(n) = rest.find(mark).filter(|n| *n > 0) else {
            job.append(mark, 0., egui::TextFormat::simple(body.clone(), ink));
            s = rest;
            continue;
        };
        if mark == "`" {
            code(
                job,
                &rest[..n],
                "text",
                Colors {
                    text: mix(c.text, highlight, 0.86),
                    ..c
                },
            );
        } else {
            let mut style = egui::TextFormat::simple(
                if mark == "**" {
                    bold(c.size)
                } else {
                    body.clone()
                },
                if mark == "**" { highlight } else { ink },
            );
            style.italics = mark == "*";
            job.append(&rest[..n], 0., style);
        }
        s = &rest[n + mark.len()..];
    }
}

pub(super) fn formatted(s: &str, language: Option<&str>, c: Colors) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    for row in s.split_inclusive('\n') {
        let line = row.trim_end_matches(['\n', '\r']);
        if let Some(language) = language {
            code(&mut job, line, language, c);
        } else {
            inline(&mut job, line, c);
        }
        if row.ends_with('\n') {
            job.append("\n", 0., egui::TextFormat::simple(font(c.size), c.text));
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_presets_keep_host_order_and_local_ids() {
        assert_eq!(SCHEMES.len(), 24);
        let items = json!(["custom", "exocore", "quiet-light", "dracula-dark"]);
        assert_eq!(
            names_for_terminal(items.as_array().unwrap()),
            [
                ("custom", None),
                ("Exocore", Some(5)),
                ("Quiet Light", Some(28)),
                ("Dracula Dark", Some(10))
            ]
        );
        assert_eq!(name(4), "Mono");
    }

    #[test]
    fn syntax_tap_previews_until_explicit_apply() {
        let ctx = egui::Context::default();
        install(&ctx);
        let mut index = 0;
        let choices = [("Exocore", Some(5)), ("ANSI Dark", Some(6))];
        let mut render = |click: Option<(f32, bool)>| {
            let mut applied = false;
            let events = click.map_or_else(Vec::new, |(y, pressed)| {
                let pos = pos2(188., y);
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]
            });
            let out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(320., 510.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let c = Colors::load(ui, &Value::Null);
                    c.apply(ui);
                    applied |= choose(ui, c, &choices, &mut index, "Apply syntax");
                },
            );
            let previews_ansi = out.shapes.iter().any(|shape| match &shape.shape {
                egui::Shape::Text(v) => v.galley.text().contains("// ANSI Dark · Rust"),
                _ => false,
            });
            (applied, index, previews_ansi)
        };
        assert_eq!(render(None), (false, 0, false));
        assert_eq!(render(Some((175., true))), (false, 0, false));
        assert_eq!(render(Some((175., false))), (false, 1, true));
        assert_eq!(render(Some((480., true))), (false, 1, true));
        assert_eq!(render(Some((480., false))), (true, 1, true));
    }
}
