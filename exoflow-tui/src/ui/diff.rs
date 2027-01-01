//! Preserve literal +/- markers, including in monochrome terminals.
use super::theme::Theme;
use ratatui::style::Color;
pub fn line_color(line: &str, t: Theme) -> Color {
    if line.starts_with("@@") {
        t.accent
    } else if ["diff ", "index ", "+++ ", "--- "]
        .iter()
        .any(|prefix| line.starts_with(prefix))
    {
        t.muted
    } else if line.starts_with('+') {
        t.success
    } else if line.starts_with('-') {
        t.error
    } else {
        t.text
    }
}
pub fn stats(body: &str) -> (usize, usize) {
    let mut result = (0, 0);
    for row in body.lines() {
        if row.starts_with('+') && !row.starts_with("+++ ") {
            result.0 += 1
        }
        if row.starts_with('-') && !row.starts_with("--- ") {
            result.1 += 1
        }
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skips_headers() {
        assert_eq!(
            stats("diff --git a b\n--- a/a\n+++ b/b\n@@ -1 +1 @@\n-old\n+new\n+more"),
            (2, 1)
        );
    }
}
