use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Deserialize;
use std::{io::IsTerminal, sync::OnceLock};

#[derive(Deserialize)]
struct Sprite {
    width: usize,
    height: usize,
    palette: Vec<String>,
    data: String,
}

fn sprite() -> &'static Sprite {
    static SPRITE: OnceLock<Sprite> = OnceLock::new();
    SPRITE.get_or_init(|| {
        serde_json::from_str(include_str!("../resources/fox-sprite.json"))
            .expect("valid embedded fox sprite")
    })
}

fn tint_color(source: &str, accent: &str) -> String {
    let Some(source) = parse_rgb(source) else {
        return source.to_owned();
    };
    let Some(accent) = parse_rgb(accent) else {
        return format!("#{:02x}{:02x}{:02x}", source.0, source.1, source.2);
    };
    let (r, g, b) = source;
    if i16::from(b) - i16::from(r) < 28 || i16::from(b) - i16::from(g) < 8 || b < 100 {
        return format!("#{r:02x}{g:02x}{b:02x}");
    }
    let strength = 0.5 + f64::from(r.max(g).max(b)) / 255.0 * 0.5;
    format!(
        "#{:02x}{:02x}{:02x}",
        (f64::from(accent.0) * strength).round() as u8,
        (f64::from(accent.1) * strength).round() as u8,
        (f64::from(accent.2) * strength).round() as u8
    )
}

fn parse_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let value = hex.strip_prefix('#')?;
    if value.len() != 6 {
        return None;
    }
    Some((
        u8::from_str_radix(&value[0..2], 16).ok()?,
        u8::from_str_radix(&value[2..4], 16).ok()?,
        u8::from_str_radix(&value[4..6], 16).ok()?,
    ))
}

fn ansi(color: &str, background: bool) -> String {
    let Some((r, g, b)) = parse_rgb(color) else {
        return String::new();
    };
    format!("\x1b[{};2;{r};{g};{b}m", if background { 48 } else { 38 })
}

/// Render the source fox sprite using terminal half-block pixels.
pub fn render_fox_sprite_lines(accent: &str, size: usize) -> Vec<String> {
    render_fox_sprite_lines_rotated(accent, size, 0)
}

/// Render the source fox sprite with a clockwise quarter-turn rotation.
pub fn render_fox_sprite_lines_rotated(accent: &str, size: usize, rotation: u8) -> Vec<String> {
    let sprite = sprite();
    let width = size.clamp(8, sprite.width) & !1;
    let rotation = rotation % 4;
    let colored = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    let Ok(pixels) = STANDARD.decode(sprite.data.as_bytes()) else {
        return Vec::new();
    };
    let color_at = |x: usize, y: usize| -> Option<String> {
        let (rotated_x, rotated_y) = match rotation {
            1 => (width.saturating_sub(1 + y), x),
            2 => (width.saturating_sub(1 + x), width.saturating_sub(1 + y)),
            3 => (y, width.saturating_sub(1 + x)),
            _ => (x, y),
        };
        let sx = (rotated_x * sprite.width / width).min(sprite.width - 1);
        let sy = (rotated_y * sprite.height / width).min(sprite.height - 1);
        let offset = (sy * sprite.width + sx) * 2;
        let index = u16::from_be_bytes([*pixels.get(offset)?, *pixels.get(offset + 1)?]) as usize;
        let color = sprite.palette.get(index)?;
        if color == "#494949" {
            None
        } else {
            Some(tint_color(color, accent))
        }
    };

    (0..width / 2)
        .map(|row| {
            let mut line = String::new();
            for x in 0..width {
                let top = color_at(x, row * 2);
                let bottom = color_at(x, row * 2 + 1);
                match (top, bottom) {
                    (None, None) => line.push(' '),
                    (Some(top), Some(bottom)) if colored => {
                        line.push_str("\x1b[0m");
                        line.push_str(&ansi(&top, false));
                        line.push_str(&ansi(&bottom, true));
                        line.push('▀');
                    }
                    (Some(_), Some(_)) => line.push('▀'),
                    (Some(top), None) if colored => {
                        line.push_str("\x1b[0m");
                        line.push_str(&ansi(&top, false));
                        line.push('▀');
                    }
                    (Some(_), None) => line.push('▀'),
                    (None, Some(bottom)) if colored => {
                        line.push_str("\x1b[0m");
                        line.push_str(&ansi(&bottom, false));
                        line.push('▄');
                    }
                    (None, Some(_)) => line.push('▄'),
                }
            }
            if colored {
                line.push_str("\x1b[0m");
            }
            line
        })
        .collect()
}
