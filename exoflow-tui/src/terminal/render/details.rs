//! Build the selectable detail rows of an open invocation. The transcript
//! cache owns the result. This module only renders data already in memory.
use super::*;
use crate::terminal::access;
use unicode_segmentation::UnicodeSegmentation;

/// Remove terminal controls before matching credentials. Reuse the permission
/// preview policy, including for a command restored from an old session.
pub(in crate::terminal) fn sanitize(input: &str) -> String {
    let mut clean = sanitize_user_text(input);
    clean.retain(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'));
    let mut output = String::with_capacity(clean.len());
    let mut private_key = false;
    for line in clean.split_inclusive('\n') {
        if line.contains("-----BEGIN ") && line.contains("PRIVATE KEY-----") {
            private_key = true;
            output.push_str("[redacted private key]");
        }
        if private_key {
            if line.contains("-----END ") && line.contains("PRIVATE KEY-----") {
                private_key = false;
                if line.ends_with('\n') {
                    output.push('\n');
                }
            }
            continue;
        }
        // A quoted JSON value or shell assignment can contain spaces. The
        // preview token filter alone would hide only the first word.
        let mut start = 0;
        for (at, sep) in line.match_indices([':', '=', ' ']) {
            if at < start
                || (sep == " " && (at == 0 || line.as_bytes()[at - 1].is_ascii_whitespace()))
            {
                continue;
            }
            let key = line[..at]
                .trim_end()
                .trim_end_matches(['\'', '"'])
                .rsplit(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-'))
                .next()
                .unwrap_or_default();
            if key.is_empty() || (sep == " " && !key.starts_with("--")) || !access::secret_key(key)
            {
                continue;
            }
            let value = line[at + 1..].trim_start();
            if value.is_empty() {
                continue;
            }
            output.push_str(&access::redact(&line[start..=at]));
            output.push_str("[redacted]");
            let end = if value.starts_with(['\'', '"']) {
                quoted_end(value)
            } else if key.to_ascii_lowercase().ends_with("authorization")
                || key.eq_ignore_ascii_case("cookie")
            {
                value.trim_end_matches('\n').len()
            } else {
                value
                    .find([' ', '\n', ';', '&', '|', ',', '}'])
                    .unwrap_or(value.len())
            };
            start = line.len() - value.len() + end;
        }
        output.push_str(&access::redact(&line[start..]));
    }
    // An embedded URL password may have no name at all.
    let mut start = 0;
    while let Some(scheme) = output[start..].find("://") {
        start += scheme + 3;
        let authority = output[start..]
            .split(['/', '?', '#', ' ', '\n', '\'', '"'])
            .next()
            .unwrap_or_default();
        if let Some(at) = authority.rfind('@') {
            output.replace_range(start..start + at, "[redacted]");
            start += "[redacted]@".len();
        }
    }
    output
}

fn quoted_end(text: &str) -> usize {
    let quote = text.as_bytes()[0];
    let mut escape = false;
    for (i, byte) in text.bytes().enumerate().skip(1) {
        if escape {
            escape = false;
        } else if quote != b'\'' && byte == b'\\' {
            escape = true;
        } else if byte == quote {
            return i + 1;
        }
    }
    text.trim_end_matches('\n').len()
}

fn token(text: &str, color: Color) -> Span<'static> {
    Span::styled(text.to_owned(), Style::default().fg(color))
}

// Shell syntax is display-only. Never perform variable expansion, path
// resolution, command substitution or any other interpreter operation.
fn shell_line(mut text: &str, t: Theme) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut executable = true;
    let mut boundary = true;
    while let Some(first) = text.chars().next() {
        let run = |accept: fn(char) -> bool| text.find(|ch| !accept(ch)).unwrap_or(text.len());
        let mut bold = false;
        let (len, color) = match first {
            ' ' => (run(|c| c == ' '), t.text),
            '#' if boundary => (text.len(), t.muted),
            '\'' | '"' | '`' => {
                if boundary {
                    executable = false;
                }
                (quoted_end(text), t.success)
            }
            ';' | '|' | '&' | '(' | ')' => {
                executable = true;
                (run(|c| matches!(c, ';' | '|' | '&' | '(' | ')')), t.warning)
            }
            '>' | '<' => (run(|c| matches!(c, '>' | '<' | '&')), t.warning),
            '$' => {
                if boundary {
                    executable = false;
                }
                let n = if text.starts_with("${") {
                    text.find('}').map_or(text.len(), |i| i + 1)
                } else {
                    1 + text[1..]
                        .find(|c: char| !c.is_alphanumeric() && c != '_')
                        .unwrap_or(text.len() - 1)
                };
                (n, t.highlight)
            }
            _ => {
                let n = run(|c| {
                    !matches!(
                        c,
                        ' ' | '\'' | '"' | '`' | '$' | ';' | '|' | '&' | '(' | ')' | '>' | '<'
                    )
                });
                let word = &text[..n];
                if executable
                    && let Some((key, _)) = word.split_once('=')
                    && !key.is_empty()
                    && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    bold = true;
                    (key.len() + 1, t.highlight)
                } else if executable && boundary {
                    executable = false;
                    bold = true;
                    (n, t.accent)
                } else if word.starts_with('-') {
                    (n, t.warning)
                } else if word.contains('/') || word.contains('\\') || word.starts_with('~') {
                    (n, t.highlight)
                } else if first.is_ascii_digit() {
                    (n, t.success)
                } else {
                    (n, t.text)
                }
            }
        };
        let mut span = token(&text[..len], color);
        if bold {
            span.style = span.style.add_modifier(Modifier::BOLD);
        }
        spans.push(span);
        boundary = matches!(first, ' ' | ';' | '|' | '&' | '(' | ')');
        text = &text[len..];
    }
    spans
}

// Wrap verbatim text, including repeated spaces and indentation. Rejoin
// the lexical spans first so a style change cannot split an emoji cluster.
fn append(
    rows: &mut Vec<TranscriptRow>,
    id: u64,
    width: usize,
    indent: usize,
    prompt: Option<Color>,
    gutter: usize,
    spans: Vec<Span<'static>>,
) {
    let plain = spans.iter().map(|s| s.content.as_ref()).collect::<String>();
    let prefix = prompt.filter(|_| width >= indent + 4);
    let offset = indent + usize::from(prefix.is_some()) * 2;
    let mut cap = width.saturating_sub(offset).max(1);
    let hanging = if cap >= gutter + 12 { gutter } else { 0 };
    let mut styles = spans.iter().scan(0, |end, span| {
        *end += span.content.len();
        Some((*end, span.style))
    });
    let mut current = styles.next();
    let first_row = rows.len();
    let push = |rows: &mut Vec<TranscriptRow>, mut body: Vec<Span<'static>>, cells: usize| {
        let first = rows.len() == first_row;
        let offset = if first { offset } else { offset + hanging };
        let text = body.iter().map(|s| s.content.as_ref()).collect();
        if first && let Some(color) = prefix {
            body.insert(0, token(&format!("{}$ ", " ".repeat(indent)), color));
        } else {
            body.insert(0, Span::raw(" ".repeat(offset)));
        }
        rows.push(TranscriptRow {
            line: Line::from(body),
            entry_id: Some(id),
            entry_row: rows.len() + 1,
            selectable_start: offset,
            plain_width: cells,
            plain_text: text,
            hard_break_before: first,
            soft_space_before: false,
            is_padding: false,
        });
    };
    let mut body: Vec<Span<'static>> = Vec::new();
    let mut cells = 0;
    let mut after_space = false;
    for (index, cluster) in plain.grapheme_indices(true) {
        while current.is_some_and(|(end, _)| end <= index) {
            current = styles.next();
        }
        let style = current.map(|(_, style)| style).unwrap_or_default();
        let cluster = if cluster.width() > cap { "?" } else { cluster };
        let n = cluster.width();
        // Move a short word to the next row as a unit. Scan each word
        // only at its first cluster and preserve spaces when copying.
        let starts_word = after_space && !cluster.starts_with(char::is_whitespace);
        after_space = cluster.ends_with(char::is_whitespace);
        let wrap_word = starts_word && cells > 0 && {
            let word = plain[index..].split_whitespace().next().unwrap_or_default();
            let size = word.width();
            size <= cap && cells + size > cap
        };
        if wrap_word || cells + n > cap {
            push(rows, std::mem::take(&mut body), cells);
            cells = 0;
            cap = width.saturating_sub(offset + hanging).max(1);
        }
        if let Some(last) = body.last_mut()
            && last.style == style
        {
            last.content.to_mut().push_str(cluster);
        } else {
            body.push(Span::styled(cluster.to_owned(), style));
        }
        cells += n;
    }
    push(rows, body, cells);
}

pub(super) fn build(
    message: &DisplayMessage,
    theme: Theme,
    width: usize,
    syntax: bool,
) -> Vec<TranscriptRow> {
    if width == 0 {
        return Vec::new();
    }
    let indent = match width {
        0..=7 => 0,
        8..=39 => 2,
        40..=79 => 4,
        _ => 6,
    };
    let mut rows = Vec::new();
    let command = message.tool_command.as_deref().filter(|s| !s.is_empty());
    if let Some(command) = command {
        for (index, line) in sanitize(command).lines().enumerate() {
            let spans = if syntax {
                shell_line(line, theme)
            } else {
                vec![token(line, theme.text)]
            };
            let continuing = index > 0 && width >= indent + 4;
            append(
                &mut rows,
                message.id,
                width,
                indent + usize::from(continuing) * 2,
                (index == 0).then_some(theme.accent),
                0,
                spans,
            );
        }
    }
    let path = message.tool_path.as_deref().filter(|s| !s.is_empty());
    if let Some(path) = path {
        for line in sanitize(path).lines() {
            append(
                &mut rows,
                message.id,
                width,
                indent,
                None,
                0,
                vec![token(line, theme.highlight)],
            );
        }
    }
    let lang = message
        .tool_language
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| path.and_then(|p| std::path::Path::new(p).extension()?.to_str()))
        .unwrap_or("");
    let name = message
        .label
        .strip_prefix("Worker ")
        .and_then(|s| s.split_once(": "))
        .map_or(message.label.as_str(), |(_, name)| name);
    let kind = exoflow_sdk::tools::local_name(name);
    let failed = message.role == MessageRole::Error;
    // The SDK returns numbered source for create and read, unified hunks for write and edit.
    let diff = matches!(kind, "write" | "edit" | "patch")
        || kind.eq_ignore_ascii_case("diff")
        || lang == "diff";
    let body_indent = indent
        + if command.is_some() && width >= 16 {
            2
        } else {
            0
        };
    for (index, line) in sanitize(&message.text).lines().enumerate() {
        let mut gutter = 0;
        let spans = if syntax && diff && !failed {
            let color = crate::ui::diff::line_color(line, theme);
            vec![token(
                line,
                if color == theme.text {
                    theme.muted
                } else {
                    color
                },
            )]
        } else if syntax
            && !failed
            && command.is_none()
            && line.len() <= 8192
            && let Some((_, code)) = parse_numbered_body(line)
        {
            let number = &line[..line.len() - code.len()];
            gutter = number.width();
            let mut spans = vec![token(number, theme.muted)];
            if is_plain_language(lang) {
                spans.push(token(&code, theme.text));
            } else {
                // Use the transcript surface across the entire preview, including wrap points.
                spans.extend(highlight_code_line(&code, lang, theme).into_iter().map(
                    |mut span| {
                        span.style.bg = None;
                        span
                    },
                ));
            }
            spans
        } else {
            let color = if failed {
                theme.error
            } else if (index == 0 && line.starts_with("Completed ·"))
                || (kind == "create" && line.starts_with("path: "))
                || (kind == "read" && line.starts_with("file: "))
                || line.starts_with("Saved output:")
            {
                theme.muted
            } else {
                theme.text
            };
            vec![token(line, color)]
        };
        append(
            &mut rows,
            message.id,
            width,
            body_indent,
            None,
            gutter,
            spans,
        );
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn palette() -> Theme {
        resolve("exocore", &serde_json::Value::Null)
    }

    #[test]
    fn command_colors_follow_theme_and_cover_pipe_redirect_and_assignment() {
        let command = "D=/tmp/logs sed -n '308,346p' src/ui.rs | head -n 9 > $D # note";
        for theme in [palette(), resolve("github-light", &serde_json::Value::Null)] {
            let spans = shell_line(command, theme);
            assert_eq!(Line::from(spans.clone()).to_string(), command);
            for (text, color) in [
                ("D=", theme.highlight),
                ("/tmp/logs", theme.highlight),
                ("sed", theme.accent),
                ("-n", theme.warning),
                ("'308,346p'", theme.success),
                ("src/ui.rs", theme.highlight),
                ("|", theme.warning),
                ("head", theme.accent),
                ("9", theme.success),
                (">", theme.warning),
                ("$D", theme.highlight),
                ("# note", theme.muted),
            ] {
                assert!(
                    spans
                        .iter()
                        .any(|s| s.content == text && s.style.fg == Some(color)),
                    "{text}"
                );
            }
        }
    }

    #[test]
    fn details_preserve_graphemes_spacing_and_selectable_offsets() {
        let mut msg = DisplayMessage::new(
            MessageRole::Tool,
            "shell-exocore".into(),
            "Completed · exit 0 · 8 ms\n  你好 👨‍👩‍👧‍👧\n    another   row".into(),
        );
        msg.id = 54;
        let command = "echo     'e\u{301}cho · 👩‍💻' && ".repeat(10);
        msg.tool_command = Some(command.clone());
        for w in [8, 32, 40, 60, 80, 100, 120] {
            let rows = build(&msg, palette(), w, true);
            assert!(rows[0].line.to_string().trim_start().starts_with("$ "));
            let mut copy = String::new();
            for (i, row) in rows.iter().enumerate() {
                assert_eq!(row.entry_row, i + 1);
                assert_eq!(row.entry_id, Some(msg.id));
                assert!(row.line.width() <= w);
                assert_eq!(row.line.width(), row.selectable_start + row.plain_width);
                assert!(!row.plain_text.ends_with('\u{200d}'));
                if i > 0 && row.hard_break_before {
                    copy.push('\n');
                }
                copy.push_str(&row.plain_text);
            }
            assert_eq!(copy, format!("{command}\n{}", msg.text));
        }
    }

    #[test]
    fn strips_control_sequences_and_credentials_including_quoted_values() {
        let safe = sanitize(concat!(
            "\x1b[33mtest\x1b[m\x1b]8;;https://hidden\x07 safe\n",
            "echo API_KEY='two words' --password \"three other words\"\n",
            "{\"token\": \"quoted words\"}\n",
            "Authorization: Bearer private_value\n",
            "https://a:credential@example.com\n",
            "-----BEGIN PRIVATE KEY-----\nkey-body\n-----END PRIVATE KEY-----\nend"
        ));
        for secret in [
            "\x1b",
            "words",
            "hidden",
            "private_value",
            "credential",
            "key-body",
        ] {
            assert!(!safe.contains(secret));
        }
        assert!(safe.starts_with("test safe"));
        assert!(safe.contains("example.com"));
        assert!(safe.ends_with("end"));
    }

    #[test]
    fn numbered_web_sources_highlight_by_extension_and_preserve_wrapped_text() {
        let theme = palette();
        for (path, code, accent) in [
            (
                "index.html",
                "<meta name=\"description\" content=\"商品 👋\">",
                "meta",
            ),
            ("server.cjs", "const http = require('node:http');", "const"),
            ("script.js", "async function loadProducts() {}", "function"),
            (
                "style.css",
                "body { background-color: green; }",
                "background-color",
            ),
            (
                "package.json",
                r#"{"name": "ExoShop", "private": true}"#,
                "\"name\"",
            ),
        ] {
            let mut msg = DisplayMessage::new(
                MessageRole::Tool,
                "Worker 1: create-exocore".into(),
                format!("    1 │ {code}"),
            );
            msg.tool_path = Some(path.into());
            for width in [32, 40, 60, 80, 100, 120] {
                let rows = build(&msg, theme, width, true);
                assert!(rows.iter().all(|r| r.line.width() <= width));
                let body = &rows[1..];
                for wrap in body.iter().skip(1) {
                    assert_eq!(
                        wrap.selectable_start,
                        body[0].selectable_start + "    1 │ ".width()
                    );
                }
                assert_eq!(
                    body.iter()
                        .map(|r| r.plain_text.as_str())
                        .collect::<String>(),
                    msg.text
                );
                assert!(
                    body.iter().flat_map(|r| &r.line.spans).any(|s| {
                        s.content.contains(accent) && s.style.fg == Some(theme.accent)
                    }),
                    "{path} at {width} columns"
                );
            }
        }
    }

    #[test]
    fn errors_diffs_and_file_previews_use_semantic_colors() {
        let t = palette();
        let mut msg = DisplayMessage::new(
            MessageRole::Tool,
            "edit-exocore".into(),
            " context\n-old\n+new".into(),
        );
        let diff = build(&msg, t, 40, true);
        for (row, color) in diff.iter().zip([t.muted, t.error, t.success]) {
            assert_eq!(row.line.spans.last().unwrap().style.fg, Some(color));
        }
        msg.label = "read-exocore".into();
        msg.tool_path = Some("/tmp/src/main.rs".into());
        msg.text = "  1 | fn main() {}".into();
        let source = build(&msg, t, 40, true);
        assert_eq!(source[0].plain_text, "/tmp/src/main.rs");
        assert_eq!(source[1].plain_text, msg.text);
        assert!(
            source[1]
                .line
                .spans
                .iter()
                .any(|s| s.style.fg == Some(t.accent))
        );
        msg.role = MessageRole::Error;
        msg.text = "missing".into();
        assert_eq!(
            build(&msg, t, 40, false)[1]
                .line
                .spans
                .last()
                .unwrap()
                .style
                .fg,
            Some(t.error)
        );
    }
}
