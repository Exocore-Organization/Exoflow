//! A chat design is inert until a local approval. Only palette indices reach storage.
use super::*;
const MARKER: &str = "ExoFlow pet design request\n";
const RULES: &str = "\n\nCreate a pixel-art pet for the description above. No tools or file changes. Return ONLY a fenced code block starting with ```exoflow-pet followed by 16 rows of exactly 16 characters and a closing fence. Palette: . transparent, 1 ink, 2 white, 3 grey, 4 mint, 5 green, 6 sky blue, 7 violet, 8 pink, 9 red, A orange, B gold. Center one expressive character with distinct ears, eyes and paws. No captions.";
const MAP: &[u8] = b".123456789AB";

#[derive(Default)]
pub(super) struct Reference {
    pub(super) pixels: Vec<u8>,
    #[cfg(target_os = "android")]
    pending: bool,
}
pub(super) fn active(input: &str) -> bool {
    input.split_whitespace().next() == Some("/pet")
}
pub(super) fn prompt(description: &str, pixels: &[u8]) -> String {
    let mut request = format!("{MARKER}/pet {description}{RULES}");
    if !pixels.is_empty() {
        request.push_str(
            "\nReference image reduced to the same palette. Adapt the silhouette and colors.\n",
        );
        for row in pixels.chunks(16) {
            for &n in row {
                request.push(MAP[n as usize] as char);
            }
            request.push('\n');
        }
    }
    request
}
pub(super) fn visible(message: &str) -> &str {
    message
        .strip_prefix(MARKER)
        .and_then(|m| m.split_once(RULES))
        .map_or(message, |(desc, _)| desc)
}
pub(super) fn streaming(message: &str) -> bool {
    message.trim_start().starts_with("```exoflow-pet")
}
fn parse(message: &str) -> Option<Vec<u8>> {
    let (_, rest) = message.split_once("```exoflow-pet")?;
    let (body, _) = rest.split_once("```")?;
    let mut art = Vec::with_capacity(256);
    for row in body.trim().lines() {
        let row = row.trim();
        if row.len() != 16 || art.len() >= 256 {
            return None;
        }
        for token in row.bytes() {
            let pixel = match token.to_ascii_uppercase() {
                b'0' | b'.' => 0,
                b'1'..=b'9' => token - b'0',
                b'A' => 10,
                b'B' => 11,
                _ => return None,
            };
            art.push(pixel);
        }
    }
    (art.len() == 256 && art.iter().any(|v| *v != 0)).then_some(art)
}
fn paint(ui: &Ui, r: Rect, pixels: &[u8], c: Colors) {
    let step = r.width() / 16.;
    for (i, &n) in pixels.iter().enumerate() {
        let (x, y) = (i % 16, i / 16);
        let color = if n > 0 {
            hex(fox::COLORS[n as usize])
        } else if (x + y) % 2 == 0 {
            c.glass
        } else {
            c.border
        };
        ui.painter().rect_filled(
            Rect::from_min_size(r.min + vec2(x as f32, y as f32) * step, Vec2::splat(step)),
            0,
            color,
        );
    }
}
pub(super) fn preview(
    ui: &mut Ui,
    message: &str,
    c: Colors,
    pet: &mut Pet,
    notice: &mut String,
) -> bool {
    let Some(art) = parse(message) else {
        return false;
    };
    Frame::new()
        .fill(c.surface)
        .inner_margin(14)
        .corner_radius(16)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 9.;
            ui.label(RichText::new("Pet preview").font(bold(17.)));
            let size = ui.available_width().min(192.);
            let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
            paint(ui, r, &art, c);
            ui.label(RichText::new("Approving replaces your Custom pet.").color(c.muted));
            ui.horizontal_wrapped(|ui| {
                if ui.button("Approve & equip").clicked() {
                    *notice = if !pet.approve_design(art) {
                        "Could not save the design."
                    } else if c.pet {
                        "Custom pet equipped."
                    } else {
                        "Pet saved. Enable pets in Appearance to see it."
                    }
                    .into();
                }
                if ui.button("Not now").clicked() {
                    *notice = "Your pet is unchanged.".into();
                }
            });
        });
    true
}
fn nearest([r, g, b, a]: [u8; 4]) -> u8 {
    if a < 100 {
        return 0;
    }
    (1..fox::COLORS.len())
        .min_by_key(|&n| {
            let [_, x, y, z] = fox::COLORS[n].to_be_bytes();
            [x.abs_diff(r), y.abs_diff(g), z.abs_diff(b)]
                .into_iter()
                .map(|v| u32::from(v).pow(2))
                .sum::<u32>()
        })
        .unwrap() as u8
}
#[cfg(not(target_os = "android"))]
fn read(file: &egui::DroppedFileHandle) -> Option<Vec<u8>> {
    use std::io::{Cursor, Read};
    let path = file.path();
    if !path.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(8388609)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 8388608 {
        return None;
    }
    let mut decoder = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !matches!(
        decoder.format(),
        Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)
    ) {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(80 * 1024 * 1024);
    decoder.limits(limits);
    Some(
        decoder
            .decode()
            .ok()?
            .thumbnail_exact(16, 16)
            .to_rgba8()
            .pixels()
            .map(|p| nearest(p.0))
            .collect(),
    )
}
pub(super) fn reference(ui: &Ui, app: &mut Native, clicked: bool) {
    let reference = &mut app.view.heights.reference;
    #[cfg(not(target_os = "android"))]
    let pixels = {
        if clicked {
            app.view.notice = "Drop a PNG or JPEG onto this window (up to 8 MiB).".into();
        }
        let Some(file) = ui.input(|i| i.raw.dropped_files.first().cloned()) else {
            return;
        };
        read(&file)
    };
    #[cfg(target_os = "android")]
    let pixels = {
        if !clicked && !reference.pending {
            return;
        }
        let data = crate::native_android::pet_image(clicked).unwrap_or_else(|| "error".into());
        reference.pending = data.is_empty();
        if reference.pending {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
            return;
        }
        if data == "cancel" {
            return;
        }
        hex::decode(data).ok().filter(|b| b.len() == 1024).map(|b| {
            b.as_chunks::<4>()
                .0
                .iter()
                .map(|&[a, r, g, b]| nearest([r, g, b, a]))
                .collect::<Vec<_>>()
        })
    };
    if let Some(pixels) = pixels.filter(|p| p.iter().any(|i| *i != 0)) {
        reference.pixels = pixels;
        app.view.notice = "Reference added. Only a 16×16 color grid goes to the model.".into();
    } else {
        app.view.notice = "Cannot use that image. Try a smaller PNG or JPEG.".into();
    }
}
pub(super) fn thumbnail(ui: &Ui, r: Rect, c: Colors, pixels: &[u8]) {
    paint(ui, r.shrink(5.), pixels, c)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_pet_preview() {
        let design = format!("```exoflow-pet\n{}```", "....123456789AB.\n".repeat(16));
        assert_eq!(parse(&design).unwrap().len(), 256);
        assert!(parse(&design.replace("B", "!")).is_none());
        assert!(parse(&design.replace("B", "AA")).is_none());
        assert_eq!(visible(&prompt("tiny owl", &[4; 256])), "/pet tiny owl");
        assert_eq!(nearest([0, 0, 0, 0]), 0);
        assert_eq!(nearest([255; 4]), 2);
    }
}
