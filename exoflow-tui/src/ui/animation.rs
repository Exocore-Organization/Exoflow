use super::{rgb::blend, theme::Theme};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub fn interval(width: u16, motion: bool) -> u64 {
    if !motion {
        1000
    } else if width < 65 {
        180
    } else {
        120
    }
}
pub fn shimmer(label: &str, t: Option<u64>, theme: Theme) -> Line<'static> {
    let Some(ms) = t else {
        return Line::from(Span::styled(
            format!("✦ {label}"),
            Style::default().fg(theme.accent),
        ));
    };
    let pulse = (ms % 1600).abs_diff(800) * 255 / 800;
    let glyph = ["✧ ", "✦ ", "✧ ", "· "][(ms / 360 % 4) as usize];
    let mut spans = vec![Span::styled(
        glyph,
        Style::default().fg(blend(theme.accent, theme.text, pulse as u8)),
    )];
    let sweep = ms % 2600 * (label.width() as u64 + 12) / 2600;
    let mut pos = 6;
    for s in label.graphemes(true) {
        let fade = 255u64.saturating_sub(sweep.abs_diff(pos) * 48);
        let fg = blend(theme.accent, theme.text, fade as u8);
        spans.push(Span::styled(
            s.to_string(),
            Style::default().fg(fg).add_modifier(Modifier::BOLD),
        ));
        pos += s.width() as u64;
    }
    Line::from(spans)
}

pub fn operation(tool: &str, command: Option<&str>) -> String {
    match tool.to_ascii_lowercase().as_str() {
        "read"
        | "read_folder-exocore"
        | "read folder"
        | "read_file"
        | "list"
        | "list_directory" => "Reading".into(),
        "search" | "grep" | "glob" | "web_search" => "Searching".into(),
        "create" | "write" | "write_file" => "Writing".into(),
        "edit" | "modify" | "apply_patch" => "Editing".into(),
        "shell" | "bash" | "terminal" => match command
            .unwrap_or_default()
            .split_whitespace()
            .take(2)
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["cargo", "test"] | ["npm", "test"] | ["pytest", ..] => "Testing".into(),
            ["cargo", "build" | "check"] | ["rustc", ..] => "Compiling".into(),
            _ => "Running shell".into(),
        },
        _ => format!("Running {tool}"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn static_and_animated() {
        let t = super::super::theme::resolve("exocore", &serde_json::Value::Null);
        let s = shimmer("Editing 界", None, t);
        assert_eq!(s.to_string(), "✦ Editing 界");
        assert_ne!(
            shimmer("Editing 界", Some(500), t),
            shimmer("Editing 界", Some(700), t)
        );
        assert_eq!(operation("shell", Some("echo cargo test")), "Running shell");
        assert_eq!(operation("shell", Some("cargo test -q")), "Testing");
    }
}
