//! Shared surfaces. All dimensions are terminal cells.
use ratatui::{
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders},
};
use unicode_width::UnicodeWidthStr;

pub fn outline<'a>(color: Color) -> Block<'a> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(color))
}
pub fn surface<'a>(color: Color) -> Block<'a> {
    Block::default().style(Style::default().bg(color))
}
pub fn fit(text: &str, max: usize) -> String {
    let text = crate::terminal::logger::strip_terminal_sequences(text);
    if text.width() <= max {
        return text;
    }
    if max == 0 {
        return String::new();
    }
    let mut used = 1;
    let mut s = String::new();
    for cluster in unicode_segmentation::UnicodeSegmentation::graphemes(text.as_str(), true) {
        used += cluster.width();
        if used > max {
            break;
        }
        s.push_str(cluster);
    }
    s.push('…');
    s
}
pub fn tabs<'a>(names: &[&'a str], active: usize, accent: Color, muted: Color) -> Line<'a> {
    Line::from(
        names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                Span::styled(
                    format!(" {} ", name),
                    if i == active {
                        Style::default()
                            .bg(accent)
                            .fg(super::theme::contrast_ink(accent))
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(muted)
                    },
                )
            })
            .collect::<Vec<_>>(),
    )
}
pub fn gauge(percent: u16, width: usize, accent: Color, muted: Color) -> Line<'static> {
    let n = width * usize::from(percent.min(100)) / 100;
    Line::from(vec![
        Span::styled("━".repeat(n), Style::default().fg(accent)),
        Span::styled("─".repeat(width - n), Style::default().fg(muted)),
    ])
}
#[derive(Clone, Copy)]
pub enum TableEdge {
    Top,
    Middle,
    Bottom,
}

/// Edges for inline tables, also used by their stacked narrow layout.
pub fn table_rule(width: usize, ascii: bool, edge: TableEdge, splits: &[usize]) -> String {
    let (left, bar, joint, right) = match (ascii, edge) {
        (true, _) => ('+', '-', '+', '+'),
        (_, TableEdge::Top) => ('╭', '─', '┬', '╮'),
        (_, TableEdge::Bottom) => ('╰', '─', '┴', '╯'),
        _ => ('├', '─', '┼', '┤'),
    };
    let mut line = String::from(left);
    let mut used = 0;
    for &size in splits.iter().take(splits.len().saturating_sub(1)) {
        line.extend(std::iter::repeat_n(bar, size + 2));
        line.push(joint);
        used += size + 3;
    }
    line.extend(std::iter::repeat_n(bar, width.saturating_sub(used + 2)));
    line.push(right);
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fit_keeps_clusters_and_removes_ansi() {
        assert_eq!(fit("\x1b[31m界👩‍💻yes", 5), "界👩‍💻…");
        assert_eq!(fit("ok", 0), "");
    }
}
