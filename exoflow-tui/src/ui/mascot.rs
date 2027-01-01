//! The supplied ExoFlow fox, pixel-hinted for two vertical pixels per terminal cell.
//! F fur, G emerald trim, S shadow, K hoodie, X features, A hoodie drawstrings.
use super::theme::FoxPalette;
use ratatui::{
    style::{Color, Style},
    text::{Line, Span, Text},
};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Thinking,
    Working,
    Success,
    Warning,
    Error,
    Sleeping,
}

const HD: [&str; 16] = [
    "            G   ",
    "    GG     GFG  ",
    "   GFFG   GFFFG ",
    "   GFSFGGGFSGFG ",
    "   GFGSFFFFFGSG ",
    "   GSFFFFFFFFSG ",
    "  GFFFFFFFFFXFG ",
    " GFGFFFXFFFXFFFG",
    "GFFSFFFXFFFFXFG ",
    "GFFGSFSFFXFXSFG ",
    "GSFFGGFFFFXFGG  ",
    "GSFFSGKKGGGGKKG ",
    " GSSGKKKAKKAKKKG",
    "  GGKKKKAKKAKKKG",
    "    KSFFSKKSFFSK",
    "     FFFF  FFFF ",
];
const STANDARD: [&str; 12] = [
    "   G      G ",
    "  GFG    GFG",
    "  GSGFGGFGSG",
    "  GSFFFFFFSG",
    "   FFFFFFXF ",
    " GFFFXFFXFFG",
    "GFFGFXFFFXF ",
    "GFFSSFFXFFG ",
    "GSFGKGGGGKKG",
    " GGKKKAKAKKG",
    "  GKFFSKSFFK",
    "    FF   FF ",
];
const SMALL: [&str; 8] = [
    "  G   G ", " GFGFGFG", " GFFFFFG", " FFXFXF ", "FFGFFFFG", "FGKGGGKG", " GKKAKAK", "  FF FF ",
];
const MINI: [&str; 4] = ["F  F", "FFFF", "FXFX", "GKKG"];

pub fn size(settings: &Value, available: usize) -> usize {
    let cap = match settings["mascot"].as_str() {
        Some("off") => 0,
        Some("minimal") => 4,
        Some("compact") => 8,
        Some("standard") => 12,
        _ => 16,
    };
    [16, 12, 8, 4]
        .into_iter()
        .find(|n| *n <= cap.min(available))
        .unwrap_or(0)
}

pub fn render(n: usize, p: FoxPalette, state: State, mono: bool) -> Text<'static> {
    let pixels: &[&str] = match n {
        16 => &HD,
        12 => &STANDARD,
        8 => &SMALL,
        4 => &MINI,
        _ => return Text::default(),
    };
    let color = |x: usize, y: usize| -> Option<Color> {
        let mut b = pixels[y].as_bytes()[x];
        // Close the tall eye when the terminal loses focus.
        if state == State::Sleeping && matches!((n, x, y), (16, 7, 7) | (12, 5, 5)) {
            b = b'F';
        }
        Some(match b {
            b'F' => p.fur,
            b'G' => p.trim,
            b'S' => p.shade,
            b'A' => p.accent,
            b'K' => p.hoodie,
            b'X' => p.ink,
            _ => return None,
        })
    };
    Text::from(
        (0..n / 2)
            .map(|row| {
                let mut line = Line::default();
                for x in 0..n {
                    let a = color(x, row * 2);
                    let b = color(x, row * 2 + 1);
                    let span = if mono {
                        Span::raw(match (a, b) {
                            (None, None) => " ",
                            (Some(c), _) | (_, Some(c)) if c == p.ink || b == Some(p.ink) => "·",
                            (Some(c), _) if c == p.hoodie => "▒",
                            (None, _) => "▄",
                            (_, None) => "▀",
                            _ => "█",
                        })
                    } else {
                        match (a, b) {
                            (None, None) => Span::raw(" "),
                            (Some(a), Some(b)) if a == b => {
                                Span::styled("█", Style::default().fg(a))
                            }
                            (Some(a), Some(b)) => Span::styled("▀", Style::default().fg(a).bg(b)),
                            (Some(a), _) => Span::styled("▀", Style::default().fg(a)),
                            (_, Some(b)) => Span::styled("▄", Style::default().fg(b)),
                        }
                    };
                    line.push_span(span)
                }
                line
            })
            .collect::<Vec<_>>(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modes_fit_cell_budget() {
        for mode in ["hd", "standard", "compact", "minimal", "off"] {
            for width in 0..=42 {
                let n = size(&serde_json::json!({"mascot":mode}), width);
                for mono in [true, false] {
                    let t = render(n, FoxPalette::brand(None), State::Idle, mono);
                    assert_eq!(t.width(), n);
                    assert!(t.width() <= width && t.height() <= width / 2);
                    if n > 0 {
                        assert_eq!(t.height(), n / 2);
                        assert!(!t.lines.last().unwrap().to_string().trim().is_empty());
                    }
                }
            }
        }
    }
}
