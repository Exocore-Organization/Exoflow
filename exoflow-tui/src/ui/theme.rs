//! All component colours are resolved here, then reduced once at the frame boundary.
use ratatui::{Frame, style::Color};
use serde_json::Value;
use std::env;

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub accent: Color,
    pub success: Color,
    pub warning: Color,
    pub error: Color,
    pub text: Color,
    pub muted: Color,
    pub panel: Color,
    pub background: Color,
    pub border: Color,
    pub user: Color,
    pub highlight: Color,
}
pub const FOX_ACCENTS: [&str; 8] = [
    "#58a6ff", "#3fb950", "#bc8cff", "#f0883e", "#ff7b72", "#39c5cf", "#d29922", "#f778ba",
];

pub fn parse_color(hex: &str) -> Color {
    let value = hex.strip_prefix('#').unwrap_or(hex);
    if value.len() != 6 || !value.as_bytes().iter().all(u8::is_ascii_hexdigit) {
        return Color::Reset;
    }
    let c = u32::from_str_radix(value, 16).unwrap_or_default();
    Color::Rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}
pub fn resolve(name: &str, settings: &Value) -> Theme {
    let custom = &settings["customThemes"][name];
    let key = if custom.is_object() { "exocore" } else { name };
    let colors = exoflow_sdk::resolve_terminal_brand_colors(Some(key));
    let light = key.contains("light") || key == "github";
    let official = key == "exocore";
    let mut t = Theme {
        accent: parse_color(colors.accent),
        success: parse_color(colors.success),
        warning: parse_color(colors.warning),
        text: parse_color(colors.text),
        muted: parse_color(colors.muted),
        border: parse_color(colors.border),
        error: parse_color(if light { "cf222e" } else { "ff8085" }),
        panel: parse_color(if light {
            "e9eff4"
        } else if official {
            "102219"
        } else {
            "161b22"
        }),
        user: parse_color(if light {
            "dce7ef"
        } else if official {
            "103727"
        } else {
            "232c3a"
        }),
        background: parse_color(if light {
            "ffffff"
        } else if official {
            "07110c"
        } else {
            "0d1117"
        }),
        highlight: parse_color(if light {
            "055339"
        } else if official {
            "86efac"
        } else {
            "ff9f43"
        }),
    };
    if let Some(map) = custom.as_object() {
        for (token, val) in map {
            let c = parse_color(val.as_str().unwrap_or_default());
            if c == Color::Reset {
                continue;
            }
            match token.as_str() {
                "accent" => t.accent = c,
                "success" => t.success = c,
                "warning" => t.warning = c,
                "error" => t.error = c,
                "text" => t.text = c,
                "muted" => t.muted = c,
                "surface" => t.panel = c,
                "background" => t.background = c,
                "border" => t.border = c,
                "user" => t.user = c,
                "highlight" => t.highlight = c,
                _ => {}
            }
        }
    }
    t
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub enum Depth {
    Mono,
    Basic,
    Indexed,
    Rgb,
}
impl Depth {
    pub fn detect() -> Self {
        let term = env::var("TERM").unwrap_or_default();
        let color = env::var("COLORTERM").unwrap_or_default();
        if env::var_os("NO_COLOR").is_some_and(|s| !s.is_empty()) || term == "dumb" {
            Self::Mono
        } else if matches!(color.as_str(), "truecolor" | "24bit") || term.ends_with("-direct") {
            Self::Rgb
        } else if term.contains("256color") {
            Self::Indexed
        } else {
            Self::Basic
        }
    }
    pub(crate) fn convert(self, c: Color) -> Color {
        if self == Self::Mono {
            return Color::Reset;
        }
        let Color::Rgb(r, g, b) = c else { return c };
        match self {
            Self::Indexed => {
                let channel = |v: u8| match v {
                    0..=47 => 0,
                    48..=114 => 1,
                    _ => (v - 35) / 40,
                };
                Color::Indexed(16 + 36 * channel(r) + 6 * channel(g) + channel(b))
            }
            Self::Basic => {
                let max = r.max(g).max(b);
                let min = r.min(g).min(b);
                if max < 88 {
                    return Color::Black;
                }
                if max - min < 55 {
                    return if max < 195 { Color::Gray } else { Color::White };
                }
                match (r > max / 3 * 2, g > max / 3 * 2, b > max / 3 * 2) {
                    (true, true, false) => Color::LightYellow,
                    (true, false, true) => Color::LightMagenta,
                    (true, false, false) => Color::LightRed,
                    (false, true, true) => Color::LightCyan,
                    (false, true, false) => Color::LightGreen,
                    (false, false, true) => Color::LightBlue,
                    _ => Color::White,
                }
            }
            _ => c,
        }
    }
    pub fn apply(self, f: &mut Frame, theme: Theme) {
        for cell in &mut f.buffer_mut().content {
            let bg = if cell.bg == Color::Reset {
                theme.background
            } else {
                cell.bg
            };
            let fg = if cell.fg == Color::Reset {
                theme.text
            } else {
                cell.fg
            };
            cell.bg = self.convert(bg);
            cell.fg = self.convert(fg);
            if cell.fg == cell.bg
                && self != Self::Mono
                && !matches!(cell.symbol(), "█" | "▀" | "▄" | " ")
            {
                cell.fg = if matches!(cell.bg, Color::White | Color::Gray) {
                    Color::Black
                } else {
                    self.convert(theme.text)
                };
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_slicing_unicode_and_overrides() {
        assert_eq!(parse_color("❀❀"), Color::Reset);
        let t = resolve(
            "lime",
            &serde_json::json!({"customThemes":{"lime":{"accent":"#00ff00","text":"xyz"}}}),
        );
        assert_eq!(t.accent, Color::Rgb(0, 255, 0));
        assert_eq!(t.text, Color::Rgb(229, 245, 234));
    }
    #[test]
    fn fallbacks() {
        let c = Color::Rgb(0, 230, 118);
        assert_eq!(Depth::Mono.convert(c), Color::Reset);
        assert_eq!(Depth::Indexed.convert(c), Color::Indexed(42));
        assert_eq!(Depth::Basic.convert(c), Color::LightGreen);
        assert_eq!(Depth::Rgb.convert(c), c);
    }
}

/// The original white coat and emerald hoodie trim stay recognizable in every
/// scheme. Alt+1…8 can still tint the trim independently of the text theme.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FoxPalette {
    pub fur: Color,
    pub trim: Color,
    pub shade: Color,
    pub hoodie: Color,
    pub ink: Color,
    pub accent: Color,
}
impl FoxPalette {
    pub fn brand(tint: Option<Color>) -> Self {
        let trim = tint.unwrap_or_else(|| parse_color("00e676"));
        Self {
            fur: parse_color("f6fff9"),
            trim,
            shade: super::rgb::blend(trim, parse_color("ffffff"), 112),
            hoodie: parse_color("064631"),
            ink: parse_color("03180e"),
            accent: super::rgb::blend(trim, parse_color("ffffff"), 70),
        }
    }
}

pub fn contrast_ink(bg: Color) -> Color {
    if let Color::Rgb(r, g, b) = bg
        && 299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b) > 140000
    {
        Color::Black
    } else {
        Color::White
    }
}

/// The transcript uses a quieter foreground than the dashboard. Custom
/// themes keep their own semantic tokens, including the focus highlight.
pub fn transcript(name: &str, mut base: Theme) -> Theme {
    if name == "default-dark" {
        base.background = parse_color("000000");
        base.text = parse_color("E6E6E6");
        base.muted = parse_color("929292");
        base.accent = parse_color("29B6F6");
        base.highlight = base.accent;
        base.success = parse_color("55C98B");
        base.error = parse_color("F07178");
        base.warning = parse_color("E5C07B");
    } else if name == "exocore" {
        base.accent = parse_color("00D996");
        base.highlight = parse_color("00E5A0");
        base.success = parse_color("61DCA3");
        base.text = parse_color("E5EDE9");
        base.muted = parse_color("8C9994");
        base.error = parse_color("F07178");
        base.warning = parse_color("E5C07B");
    }
    base
}
