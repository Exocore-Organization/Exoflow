//! One fixed-size status surface. The same region hosts the task and worker lists.
use super::{
    r#box::{fit, gauge, tabs},
    theme::Theme,
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

pub struct Summary<'a> {
    pub model: &'a str,
    pub path: String,
    pub context: u16,
    pub tokens: String,
    pub user: &'a str,
    pub tasks: String,
}

pub struct Panel<'a> {
    pub tab: usize,
    pub entries: &'a [String],
    pub selected: usize,
    pub hint: &'a str,
}

impl Summary<'_> {
    pub fn draw(
        &self,
        f: &mut Frame,
        area: Rect,
        t: Theme,
        panel: Option<Panel<'_>>,
        links: &mut Vec<(Rect, &'static str)>,
    ) {
        if area.is_empty() {
            return;
        }
        let w = usize::from(area.width);
        let h = usize::from(area.height);
        let muted = Style::default().fg(t.muted);
        let text = Style::default().fg(t.text);
        let active = Style::default().fg(t.accent).add_modifier(Modifier::BOLD);
        let name = if w >= 13 { "ExoFlow Agent" } else { "ExoFlow" };
        let mut heading = Line::from(Span::styled(name, active));
        if w >= 22 {
            heading.push_span(Span::styled(
                format!("  v{}", env!("CARGO_PKG_VERSION")),
                muted,
            ));
        }
        if w > 38 && !self.user.is_empty() {
            let welcome = fit(
                &format!("Hi, {}", self.user),
                w.saturating_sub(heading.width() + 3),
            );
            heading.push_span(" ".repeat(w.saturating_sub(
                heading.width() + unicode_width::UnicodeWidthStr::width(welcome.as_str()),
            )));
            heading.push_span(Span::styled(welcome, text));
        }
        let mut rows = vec![heading];
        if h >= 8 {
            rows.push(Line::default())
        }
        if h >= 4 && w >= 21 {
            let labels = if w >= 32 {
                ["Conversation", "Subagents", "Tasks"]
            } else {
                ["Chat", "Agents", "Tasks"]
            };
            let mut nav = tabs(
                &labels,
                panel.as_ref().map_or(0, |p| p.tab),
                t.accent,
                t.muted,
            );
            // Derive mouse targets from the rendered spans so shorter labels
            // and changes to tab padding cannot move them out of sync.
            let mut x = area.x;
            let y = area.y + rows.len() as u16;
            for (span, command) in nav.spans.iter().zip(["", "/subagent", "/tasks"]) {
                let width = span.width() as u16;
                links.push((Rect::new(x, y, width, 1), command));
                x += width;
            }
            if w >= nav.width() + 4 {
                nav.push_span(Span::styled("  ↔", muted));
            }
            rows.push(nav);
        }
        if let Some(p) = panel {
            let slots = h.saturating_sub(rows.len() + 1).max(1);
            let start = (p.selected + 1).saturating_sub(slots);
            for (i, entry) in p.entries.iter().enumerate().skip(start).take(slots) {
                let focus = i == p.selected;
                let prefix = if focus { "› " } else { "  " };
                let line = Line::from(Span::styled(
                    format!("{prefix}{}", fit(entry, w.saturating_sub(2))),
                    if focus { active } else { text },
                ));
                rows.push(if focus {
                    line.style(Style::default().bg(t.user))
                } else {
                    line
                });
            }
            if rows.len() < h {
                rows.resize(h - 1, Line::default());
                rows.push(Line::from(Span::styled(fit(p.hint, w), muted)));
            }
        } else {
            if h >= 7 {
                rows.push(Line::default())
            }
            let label = if w >= 33 { 9 } else { 0 };
            for (key, value) in [("Model", self.model), ("Folder", self.path.as_str())] {
                let mut row = Line::default();
                if label > 0 {
                    row.push_span(Span::styled(format!("{key:<9}"), muted));
                }
                row.push_span(Span::styled(
                    fit(value, w - label),
                    if key == "Model" {
                        text
                    } else {
                        Style::default().fg(t.highlight)
                    },
                ));
                rows.push(row);
            }
            if rows.len() < h && w >= 17 {
                let mut row = Line::from(Span::styled(
                    if label > 0 { "Context  " } else { "Ctx " },
                    muted,
                ));
                let percent = format!(" ~{}%", self.context);
                let bar_width = w.saturating_sub(row.width() + percent.len()).min(15);
                row.spans
                    .extend(gauge(self.context, bar_width, t.accent, t.border).spans);
                row.push_span(Span::styled(percent, text));
                let tokens = format!("   {} tokens", self.tokens);
                if row.width() + tokens.len() <= w {
                    row.push_span(Span::styled(tokens, muted));
                }
                rows.push(row);
            }
            if rows.len() < h {
                let hint = if !self.tasks.is_empty() {
                    self.tasks.as_str()
                } else if w >= 36 {
                    "/status   /plugins   /help"
                } else {
                    "← → tabs   /help"
                };
                let hint = fit(hint, w);
                let y = area.y + rows.len() as u16;
                if !self.tasks.is_empty() {
                    links.push((
                        Rect::new(
                            area.x,
                            y,
                            unicode_width::UnicodeWidthStr::width(hint.as_str()) as u16,
                            1,
                        ),
                        "/tasks",
                    ));
                } else {
                    for command in ["/status", "/plugins", "/help"] {
                        if let Some(offset) = hint.find(command) {
                            let x = area.x
                                + unicode_width::UnicodeWidthStr::width(&hint[..offset]) as u16;
                            links.push((Rect::new(x, y, command.len() as u16, 1), command));
                        }
                    }
                }
                rows.push(Line::from(Span::styled(hint, muted)));
            }
        }
        f.render_widget(Paragraph::new(rows), area)
    }
}
