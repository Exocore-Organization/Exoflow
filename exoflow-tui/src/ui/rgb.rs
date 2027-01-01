use super::theme::{FOX_ACCENTS, Theme, parse_color};
use ratatui::style::Color;

/// Semantic spectrum with the theme's text tone mixed into the cool stops.
pub fn effort_color(level: &str, theme: Theme) -> Color {
    match level {
        "low" => theme.warning,
        "medium" => theme.success,
        "high" => blend(parse_color(FOX_ACCENTS[0]), theme.text, 72),
        "xhigh" => blend(parse_color(FOX_ACCENTS[2]), theme.text, 72),
        "max" => theme.error,
        _ => theme.accent,
    }
}

pub fn blend(from: Color, to: Color, alpha: u8) -> Color {
    let (Color::Rgb(r, g, b), Color::Rgb(x, y, z)) = (from, to) else {
        return if alpha > 127 { to } else { from };
    };
    let t = alpha as u16;
    let mix = |a: u8, b: u8| ((a as u16 * (255 - t) + b as u16 * t + 127) / 255) as u8;
    Color::Rgb(mix(r, x), mix(g, y), mix(b, z))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ends_and_midpoint() {
        let a = Color::Rgb(0, 255, 0);
        let b = Color::Rgb(255, 0, 0);
        assert_eq!(blend(a, b, 0), a);
        assert_eq!(blend(a, b, 255), b);
        assert_eq!(blend(a, b, 128), Color::Rgb(128, 127, 0));
    }
}
