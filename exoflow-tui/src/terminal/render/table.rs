//! Parse display tables from the original message on reflow. The transcript
//! owns the resulting rows, so selection and hit testing share the same layout.
use super::*;
use crate::ui::r#box::TableEdge;
use ratatui::layout::Alignment;

type Row = Vec<String>;
const MAX_COLUMNS: usize = 12;

struct Table<'a> {
    title: &'a str,
    align: Vec<Option<Alignment>>,
    rows: Vec<Row>,
}

// Split only at unescaped delimiters outside inline code. Empty fields are
// significant, even when the model uses an outer pair of Markdown pipes.
fn cells(line: &str, separator: char) -> Option<Row> {
    let mut text = line.trim();
    if !text.contains(separator) || text.len() > 16384 {
        return None;
    }
    if let Some(rest) = text.strip_prefix(separator) {
        text = rest;
    }
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&separator) => {
                chars.next();
                cell.push(separator);
            }
            '`' => {
                quoted = !quoted;
                cell.push(c);
            }
            c if c == separator && !quoted => {
                row.push(cell.trim().to_owned());
                if row.len() > MAX_COLUMNS {
                    return None;
                }
                cell.clear();
            }
            '\t' => cell.push(' '),
            _ => cell.push(c),
        }
    }
    if !cell.is_empty() {
        row.push(cell.trim().to_owned());
    }
    (2..=MAX_COLUMNS).contains(&row.len()).then_some(row)
}

fn separator(line: &str, delim: char, columns: usize) -> Option<Vec<Option<Alignment>>> {
    let rule = line.trim();
    if rule.chars().count() >= 3
        && rule
            .chars()
            .all(|c| matches!(c, '─' | '━' | '┼' | '┿' | '┬' | '┴' | '-'))
    {
        return Some(vec![None; columns]);
    }
    let fields = cells(rule, delim)?;
    if fields.len() != columns {
        return None;
    }
    fields
        .iter()
        .map(|f| {
            let bar = f.trim_matches(':');
            if bar.is_empty() || !bar.chars().all(|c| c == '-' || c == '─') {
                return None;
            }
            Some(match (f.starts_with(':'), f.ends_with(':')) {
                (true, true) => Some(Alignment::Center),
                (false, true) => Some(Alignment::Right),
                (true, false) => Some(Alignment::Left),
                _ => None,
            })
        })
        .collect()
}

fn parse<'a>(lines: &[&'a str]) -> Option<(usize, Table<'a>)> {
    let tag = crate::parser::table_title(lines[0]);
    let mut i = usize::from(tag.is_some());
    let first = lines.get(i)?.trim();
    let delim = if first.contains('│') { '│' } else { '|' };
    let header = cells(first, delim)?;
    let n = header.len();
    i += 1;
    let rule = separator(lines.get(i)?, delim, n);
    if tag.is_none() && rule.is_none() && delim != '│' && !first.starts_with('|') {
        return None;
    }
    i += usize::from(rule.is_some());
    let mut rows = vec![header];
    let mut bytes = first.len();
    while let Some(&raw) = lines.get(i) {
        let s = raw.trim();
        if s.is_empty() || s.starts_with("```") || s.starts_with("~~~") {
            break;
        }
        bytes += raw.len();
        if bytes > 256 * 1024 || rows.len() >= 2048 {
            break;
        }
        if let Some(row) = cells(raw, delim) {
            if row.len() != n {
                break;
            }
            rows.push(row);
        } else if delim == '│'
            && rows.len() > 1
            && !s.contains(delim)
            && !s.starts_with(['#', '<', '>', '*', '-'])
            && (rows.last()?[n - 1].ends_with(',')
                || lines.get(i + 1).is_some_and(|next| next.contains(delim)))
        {
            // Pasted terminal text can contain a physical wrap in the last cell.
            let last = &mut rows.last_mut()?[n - 1];
            last.push(' ');
            last.push_str(s);
        } else {
            break;
        }
        i += 1;
    }
    if rows.len() < 2 {
        return None;
    }
    if tag.is_some()
        && lines
            .get(i)
            .is_some_and(|l| l.trim() == "</box-table-exocore>")
    {
        i += 1;
    }
    Some((
        i,
        Table {
            title: tag.unwrap_or(""),
            align: rule.unwrap_or_else(|| vec![None; n]),
            rows,
        },
    ))
}

pub(super) fn render(
    lines: &[&str],
    theme: Theme,
    width: usize,
    ascii: bool,
) -> Option<(usize, Vec<Line<'static>>)> {
    if width < 12 {
        return None;
    }
    let Some((used, table)) = parse(lines) else {
        return properties(lines, theme, width);
    };
    let frame = FrameStyle {
        theme,
        ascii,
        width: width.min(CARD_MAX_WIDTH),
    };
    Some((used, frame.draw(table)))
}

fn properties(lines: &[&str], theme: Theme, width: usize) -> Option<(usize, Vec<Line<'static>>)> {
    // A short run of metadata labels, such as Project, License and README.
    fn field(line: &str) -> Option<(&str, &str)> {
        let (key, value) = line.trim().split_once(": ")?;
        let key = key.trim_matches('*');
        (key.width() <= 18
            && key.starts_with(char::is_alphabetic)
            && key.chars().all(|ch| ch.is_alphanumeric() || ch == ' '))
        .then_some((key, value))
    }
    field(lines[0])?;
    let fields: Vec<_> = lines
        .iter()
        .take(48)
        .map_while(|line| field(line))
        .collect();
    if fields.len() < 3 {
        return None;
    }
    let pad = fields.iter().map(|(k, _)| k.width()).max()? + 2;
    if pad + 12 > width {
        return None;
    }
    let mut out = vec![];
    for (key, value) in &fields {
        let val = Line::from(inline_spans(value, theme, Style::default().fg(theme.text)));
        for (j, part) in wrap_styled_line(&val, width - pad).into_iter().enumerate() {
            let prefix = if j == 0 {
                format!("{key}{}", " ".repeat(pad - key.width()))
            } else {
                " ".repeat(pad)
            };
            let mut line = Line::from(Span::styled(prefix, Style::default().fg(theme.muted)));
            line.spans.extend(part.line.spans);
            out.push(line);
        }
    }
    Some((fields.len(), out))
}

/// Prefer a path segment or word boundary to a split in the middle of a
/// filename. Long segments still use the normal grapheme-aware wrapper.
fn wrap_cell(line: &Line<'static>, width: usize) -> Vec<WrappedStyled> {
    if let [span] = line.spans.as_slice()
        && span.width() > width
        && !span.content.contains(' ')
        && span.content.contains(['/', '-', '_'])
    {
        let mut parts = Vec::new();
        let mut current = String::new();
        for segment in span.content.split_inclusive(['/', '-', '_']) {
            if !current.is_empty() && current.width() + segment.width() > width {
                parts.extend(wrap_styled_line(
                    &Line::from(Span::styled(std::mem::take(&mut current), span.style)),
                    width,
                ));
            }
            current.push_str(segment);
        }
        parts.extend(wrap_styled_line(
            &Line::from(Span::styled(current, span.style)),
            width,
        ));
        return parts;
    }
    wrap_styled_line(line, width)
}

struct FrameStyle {
    theme: Theme,
    ascii: bool,
    width: usize,
}

impl FrameStyle {
    fn draw(&self, table: Table<'_>) -> Vec<Line<'static>> {
        let columns = table.align.len();
        let mut sizes = vec![0; columns];
        let mut numeric = vec![true; columns];
        for (r, row) in table.rows.iter().enumerate() {
            for (j, item) in row.iter().enumerate() {
                sizes[j] = sizes[j].max(item.width().max(2));
                if r > 0 && !item.starts_with(|c: char| c.is_ascii_digit()) {
                    numeric[j] = false;
                }
            }
        }
        let mut out = vec![];
        let available = self.width.saturating_sub(3 * columns + 1);
        let stacked =
            available < columns * 9 || (self.width < 48 && sizes.iter().sum::<usize>() > available);
        if stacked {
            sizes = vec![self.width - 4];
        } else {
            // Share the available cells between wide fields. Small fields
            // (counts, names, units) stop growing at their natural size.
            let mut remaining = available;
            let mut order: Vec<_> = (0..columns).collect();
            order.sort_by_key(|&j| sizes[j]);
            for (next, &j) in order.iter().enumerate() {
                sizes[j] = sizes[j].min(remaining / (columns - next));
                remaining -= sizes[j];
            }
            sizes[columns - 1] += remaining;
        }
        let rule = |edge| {
            Line::styled(
                crate::ui::r#box::table_rule(self.width, self.ascii, edge, &sizes),
                Style::default().fg(self.theme.border),
            )
        };
        if !table.title.is_empty() {
            let title = Span::styled(
                table.title.to_owned(),
                Style::default()
                    .fg(self.theme.accent)
                    .add_modifier(Modifier::BOLD),
            );
            out.extend(
                wrap_styled_line(&Line::from(title), self.width)
                    .into_iter()
                    .map(|w| w.line),
            );
        }
        out.push(rule(TableEdge::Top));
        let mut align = table.align;
        for (a, number) in align.iter_mut().zip(numeric) {
            if number && a.is_none() {
                *a = Some(Alignment::Right);
            }
        }
        let mut prev_wrapped = false;
        for (r, row) in table.rows.iter().enumerate() {
            let header = r == 0;
            let mut cells = vec![];
            for (j, text) in row.iter().enumerate() {
                let base = if header {
                    Style::default()
                        .fg(self.theme.text)
                        .bg(self.theme.panel)
                        .add_modifier(Modifier::BOLD)
                } else if j == 0 {
                    Style::default().fg(self.theme.accent)
                } else {
                    Style::default().fg(self.theme.text)
                };
                cells.push(Line::from(inline_spans(text, self.theme, base)));
            }
            if stacked {
                if header {
                    let labels = cells
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(if self.ascii { " / " } else { " · " });
                    cells = vec![Line::from(Span::styled(
                        labels,
                        Style::default()
                            .fg(self.theme.text)
                            .add_modifier(Modifier::BOLD),
                    ))];
                } else if columns == 3 && cells[0].width() + cells[1].width() + 2 <= sizes[0] {
                    let right = cells.remove(1);
                    let space = sizes[0] - cells[0].width() - right.width();
                    cells[0].push_span(" ".repeat(space));
                    cells[0].spans.extend(right.spans);
                } else if columns > 2 {
                    for (line, label) in cells.iter_mut().zip(&table.rows[0]).skip(1) {
                        line.spans.insert(
                            0,
                            Span::styled(
                                format!("{label}  "),
                                Style::default().fg(self.theme.muted),
                            ),
                        );
                    }
                }
            }
            let parts: Vec<_> = cells
                .iter()
                .enumerate()
                .map(|(j, c)| wrap_cell(c, sizes[if stacked { 0 } else { j }]))
                .collect();
            let height = parts.iter().map(Vec::len).max().unwrap_or(1);
            if r > 0 && (stacked || r == 1 || prev_wrapped || height > 1) {
                out.push(rule(TableEdge::Middle));
            }
            prev_wrapped = height > 1;
            if stacked {
                for part in parts.iter().flatten() {
                    out.push(self.row([Some(part)], &sizes, &[None], header));
                }
            } else {
                for y in 0..height {
                    out.push(self.row(
                        parts.iter().map(|lines| lines.get(y)),
                        &sizes,
                        &align,
                        header,
                    ));
                }
            }
        }
        out.push(rule(TableEdge::Bottom));
        out
    }

    fn row<'a>(
        &self,
        cells: impl IntoIterator<Item = Option<&'a WrappedStyled>>,
        sizes: &[usize],
        align: &[Option<Alignment>],
        header: bool,
    ) -> Line<'static> {
        let edge = Span::styled(
            if self.ascii { "|" } else { "│" },
            Style::default().fg(self.theme.border),
        );
        let mut line = Line::from(edge.clone());
        let bg = if header {
            Style::default().bg(self.theme.panel)
        } else {
            Style::default()
        };
        for (j, part) in cells.into_iter().enumerate() {
            let free = sizes[j].saturating_sub(part.map_or(0, |p| p.width));
            let left = match align[j] {
                Some(Alignment::Right) => free,
                Some(Alignment::Center) => free / 2,
                _ => 0,
            };
            line.push_span(Span::styled(" ".repeat(left + 1), bg));
            if let Some(p) = part {
                line.spans
                    .extend(p.line.spans.iter().cloned().map(|s| s.patch_style(bg)));
            }
            line.push_span(Span::styled(" ".repeat(free - left + 1), bg));
            line.push_span(edge.clone());
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(source: &str, width: usize, ascii: bool) -> Vec<String> {
        let t = resolve("exocore", &serde_json::json!({}));
        markdown_lines(source, t, width, ascii)
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn plain_tables_keep_wrapped_descriptions_and_text_after_the_table() {
        let source = "Subsystem │ Files │ Description\n──────────────────────────\nanim/ │ 22 files │ Gaits, IK, creatures,\nmotion planning, shadows\nfxkit/ │ 6 files │ Effects\n\nSummary outside";
        let text = lines(source, 80, false);
        assert!(text[0].starts_with('╭'));
        assert_eq!(text.last().unwrap(), "Summary outside");
        assert!(text.join("").contains("motion planning, shadows"));
        let boundaries = |row: &str| {
            row.match_indices('│')
                .map(|(i, _)| row[..i].width())
                .collect::<Vec<_>>()
        };
        for row in text.iter().filter(|r| r.starts_with('│')) {
            assert_eq!(row.width(), 80);
            assert_eq!(boundaries(row), boundaries(&text[1]));
        }
    }

    #[test]
    fn title_alignment_escapes_code_and_ordinary_text() {
        let example = "<box-table-exocore title=\"Results\">\n| Name | Value |\n| :--- | ---: |\n| a\\|b | `x|y` |\n</box-table-exocore>\nEnd.";
        let text = lines(example, 40, true);
        assert_eq!(text[0], "Results");
        assert!(text[4].starts_with("| a|b "));
        assert!(text[4].ends_with(" x|y |"));
        assert_eq!(text.last().unwrap(), "End.");
        assert!(text.iter().all(|s| s.is_ascii()));
        for marker in ["```", "~~~"] {
            let code = lines(&format!("{marker}md\n{example}\n{marker}"), 80, false).join("\n");
            assert!(code.contains("<box-table-exocore"));
            assert!(!code.contains('╭'));
        }
        for raw in [
            "one | two\nthree | four",
            "A | B\n---|---\n1 | 2 | 3",
            "a │ b\nplain",
            "run `a | b`\n---\na | b",
        ] {
            assert!(!lines(raw, 60, false).join("").contains('╭'));
        }
    }

    #[test]
    fn responsive_tables_preserve_graphemes_and_long_paths() {
        let name = "spritecook-generate-sprites/references/character-workflows.md";
        let path = format!("👩🏽‍💻{}e\u{301}", "界👩🏽‍💻".repeat(20));
        let data = format!("Skill │ Description\n─────────────────\n{name} │ {path}\nNext │ ok");
        for width in 12..=122 {
            let txt = lines(&data, width, false);
            assert!(txt.iter().all(|r| r.width() <= width), "{width} {txt:?}");
            let joined: String = (1..=2)
                .flat_map(|col| txt.iter().filter_map(move |s| s.split('│').nth(col)))
                .flat_map(str::chars)
                .filter(|c| !c.is_whitespace() && !matches!(*c, '│'))
                .collect();
            assert!(
                joined.contains(name) && joined.contains(&path),
                "{width} {joined}"
            );
        }
    }

    #[test]
    fn wrapped_path_segments_keep_the_active_theme() {
        let source =
            "Path | Description\n--- | ---\nsrc/terminal/render/table.rs | Conversation tables";
        for name in ["exocore", "github-light"] {
            let theme = resolve(name, &serde_json::json!({}));
            let lines = markdown_lines(source, theme, 25, false);
            for segment in ["terminal/", "table.rs"] {
                let span = lines
                    .iter()
                    .flat_map(|line| &line.spans)
                    .find(|s| s.content.contains(segment))
                    .unwrap();
                assert_eq!(span.style.fg, Some(theme.accent));
            }
        }
    }

    #[test]
    fn metadata_hangs_at_value_column_and_avoids_ordinary_urls() {
        let txt = lines(
            "Project: skills\nLocation: src/long/folder/with/name\nLicense: MIT",
            28,
            false,
        );
        assert_eq!(txt[0], "Project   skills");
        assert_eq!(txt[3], "License   MIT");
        assert_eq!(txt[2].chars().take_while(|c| *c == ' ').count(), 10);
        assert_eq!(
            lines("http://local\nhttp://local\nhttp://local", 28, false)[0],
            "http://local"
        );
    }
}
