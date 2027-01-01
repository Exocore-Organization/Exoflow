//! Render the local inventory without fetching manifests or probing servers.
use super::{
    App, Picker, PickerKind, logger,
    plugins::{Item, server_description, server_source, tab},
    render,
};
use crate::ui::{
    r#box::{fit, surface, tabs},
    theme::{Theme, contrast_ink},
};
use ratatui::{
    Frame,
    layout::{Margin, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
};
use unicode_width::UnicodeWidthStr;

pub(super) fn height(picker: &Picker) -> Option<u16> {
    match picker.kind {
        PickerKind::PluginAction => Some(11),
        PickerKind::PluginConfirm => Some(12),
        kind if tab(kind).is_some() => Some(10 + picker.options.len().clamp(3, 8) as u16),
        _ => None,
    }
}

fn row(area: Rect, offset: u16) -> Rect {
    Rect::new(area.x, area.y + offset, area.width, 1)
}

fn selected_style(theme: Theme) -> Style {
    Style::default()
        .fg(contrast_ink(theme.accent))
        .bg(theme.accent)
        .add_modifier(Modifier::BOLD)
}

impl Item {
    fn status(&self, app: &App) -> String {
        if self.enabled(&app.settings) == Some(false) {
            return "disabled".into();
        }
        match self {
            Self::Server(name) => app.plugin_health.summary(name),
            Self::Skill { project, .. } => if *project { "project" } else { "global" }.into(),
            Self::Listing(e) => {
                let op = if app.settings["mcpServers"].get(&e.name).is_some() {
                    "update"
                } else {
                    "install"
                };
                format!("{} · {op}", e.version)
            }
            _ => String::new(),
        }
    }

    fn details(&self, app: &App) -> [String; 3] {
        match self {
            Self::Server(name) => {
                let cfg = &app.settings["mcpServers"][name];
                let transport = if cfg["url"].is_string() {
                    "HTTP"
                } else {
                    "stdio"
                };
                let version = cfg["version"].as_str().unwrap_or("custom");
                let startup = cfg["startup"].as_str().unwrap_or("off");
                [
                    format!("MCP · {transport} · {version} · startup {startup}"),
                    server_description(cfg).to_owned(),
                    server_source(cfg).into(),
                ]
            }
            Self::Skill {
                name,
                managed,
                project,
            } => [
                if *managed {
                    "Managed project skill"
                } else if *project {
                    "Workspace skill"
                } else {
                    "Global skill"
                }
                .into(),
                format!(
                    "Mention @{} to include instructions",
                    name.trim_end_matches(".md")
                ),
                "Treat the contents as untrusted text".into(),
            ],
            Self::Listing(e) => [
                format!("{} · {} · HTTP", e.name, e.version),
                e.description.clone(),
                e.url.clone(),
            ],
            Self::AddServer => [
                "Connect an MCP server".into(),
                "HTTPS, local HTTP or stdio".into(),
                "Review local executables before use".into(),
            ],
            Self::InstallSkill => [
                "Install a Markdown skill".into(),
                "Provide a local path or HTTPS URL".into(),
                "Review the source before installing".into(),
            ],
            Self::CatalogHelp => [
                "No entries in the local catalog".into(),
                "Add reviewed services to plugins/catalog.json".into(),
                "Enter shows the full path".into(),
            ],
        }
    }
}

fn item_line(item: &Item, app: &App, theme: Theme, active: bool, width: usize) -> Line<'static> {
    let marker = match (active, item.enabled(&app.settings)) {
        (true, _) => "› ",
        (_, Some(true)) => "● ",
        (_, Some(false)) => "○ ",
        _ => "+ ",
    };
    let status = item.status(app);
    let status = if status.width() + 12 <= width {
        status
    } else {
        String::new()
    };
    let name = fit(item.name(), width.saturating_sub(3 + status.width()));
    let space = width.saturating_sub(2 + name.width() + status.width());
    let hint = if active {
        Style::default()
    } else {
        Style::default().fg(theme.muted)
    };
    Line::from(vec![
        Span::raw(marker),
        Span::raw(name),
        Span::raw(" ".repeat(space)),
        Span::styled(status, hint),
    ])
    .style(if active {
        selected_style(theme)
    } else {
        Style::default().fg(theme.text)
    })
}

fn review(frame: &mut Frame<'_>, area: Rect, picker: &Picker, theme: Theme) {
    let w = area.width as usize;
    let title = if w >= 42 {
        "Review plugin change   PgUp/PgDn scroll"
    } else {
        "Review · PgUp/PgDn"
    };
    let heading = Style::default()
        .fg(theme.warning)
        .add_modifier(Modifier::BOLD);
    if area.height >= 2 {
        frame.render_widget(Line::styled(fit(title, w), heading), row(area, 0));
    }
    let rows = render::wrap_input_lines(&logger::strip_terminal_sequences(&picker.title), w);
    let room = area.height.saturating_sub(2) as usize;
    let offset = picker
        .query
        .parse::<usize>()
        .unwrap_or(0)
        .min(rows.len().saturating_sub(room));
    for (i, text) in rows.iter().skip(offset).take(room).enumerate() {
        frame.render_widget(
            Line::styled(&*text.text, Style::default().fg(theme.text)),
            row(area, i as u16 + 1),
        );
    }
    let choices = picker
        .options
        .iter()
        .enumerate()
        .map(|(i, title)| {
            let active = i == picker.selected;
            let mark = if active { "›" } else { " " };
            Span::styled(
                format!("{mark} {title} "),
                if active {
                    selected_style(theme)
                } else {
                    Style::default().fg(theme.text)
                },
            )
        })
        .collect::<Vec<_>>();
    frame.render_widget(Line::from(choices), row(area, area.height - 1));
}

pub(super) fn draw(
    frame: &mut Frame<'_>,
    area: Rect,
    picker: &Picker,
    app: &App,
    theme: Theme,
) -> bool {
    if height(picker).is_none() {
        return false;
    }
    frame.render_widget(surface(theme.panel), area);
    let area = area.inner(Margin {
        horizontal: if area.width > 50 {
            2
        } else {
            u16::from(area.width > 4)
        },
        vertical: u16::from(area.height >= 11),
    });
    if area.is_empty() {
        return true;
    }
    if picker.kind == PickerKind::PluginConfirm {
        review(frame, area, picker, theme);
        return true;
    }
    let browser = &app.plugin_browser;
    let w = area.width as usize;
    let h = area.height;
    let bold = Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD);
    let muted = Style::default().fg(theme.muted);
    let mut y = 0;
    let action = picker.kind == PickerKind::PluginAction;
    let selection = if action {
        browser.back.as_ref().map_or(0, |p| p.selected)
    } else {
        picker.selected
    };
    let current = browser.item(selection);
    if h >= 5 {
        let counts = browser.counts;
        let title = if action {
            format!("Plugins  /  {}", picker.title)
        } else if w >= 34 {
            format!("Plugins   {} installed · {} listed", counts[0], counts[1])
        } else {
            format!("Plugins · {} installed", counts[0])
        };
        frame.render_widget(Line::styled(fit(&title, w), bold), row(area, y));
        y += 1;
    }
    if let Some(index) = tab(picker.kind) {
        if h >= 3 {
            let names = if w >= 37 {
                ["Installed", "Marketplace", "MCP", "Skills"]
            } else {
                ["Installed", "Market", "MCP", "Skills"]
            };
            let line = if w >= 32 {
                tabs(&names, index, theme.accent, theme.muted)
            } else {
                Line::styled(
                    fit(
                        &format!("← {} ({}) →", names[index], browser.counts[index]),
                        w,
                    ),
                    bold,
                )
            };
            frame.render_widget(line, row(area, y));
            y += 1;
        }
        if h >= 4 {
            let query = if picker.query.is_empty() {
                "Type to search".into()
            } else {
                format!("{} · {} found", picker.query, picker.options.len())
            };
            frame.render_widget(
                Line::from(vec![
                    Span::styled("⌕  ", bold),
                    Span::styled(
                        fit(&query, w.saturating_sub(3)),
                        if picker.query.is_empty() {
                            muted
                        } else {
                            Style::default().fg(theme.text)
                        },
                    ),
                ]),
                row(area, y),
            );
            y += 1;
        }
    }
    let footer = u16::from(h >= 6);
    let details = if h >= 9 {
        3
    } else if h >= 7 {
        1
    } else {
        0
    };
    let room = h - y - footer - details;
    let count = picker.options.len();
    let start = picker
        .selected
        .saturating_add(1)
        .saturating_sub(room as usize);
    if count == 0 {
        let hint = if picker.query.is_empty() {
            "None installed · → browse catalog"
        } else {
            "No matches · Ctrl+U clears search"
        };
        frame.render_widget(Line::styled(fit(hint, w), muted), row(area, y));
    }
    for (n, label) in picker
        .options
        .iter()
        .enumerate()
        .skip(start)
        .take(room as usize)
    {
        let active = n == picker.selected;
        let rect = row(area, y + (n - start) as u16);
        if active {
            frame.render_widget(surface(theme.accent), rect);
        }
        if action {
            let style = if active {
                selected_style(theme)
            } else {
                Style::default().fg(theme.text)
            };
            frame.render_widget(
                Line::styled(
                    format!(
                        "{} {}",
                        if active { "›" } else { " " },
                        fit(label, w.saturating_sub(2))
                    ),
                    style,
                ),
                rect,
            );
        } else if let Some(item) = browser.item(n) {
            frame.render_widget(item_line(item, app, theme, active, w), rect);
        }
    }
    if let Some(item) = current
        && details > 0
    {
        for (i, detail) in item.details(app).iter().take(details as usize).enumerate() {
            let style = if i == 0 {
                bold
            } else if i == 1 {
                Style::default().fg(theme.text)
            } else {
                muted
            };
            frame.render_widget(
                Line::styled(fit(detail, w), style),
                row(area, h - footer - details + i as u16),
            );
        }
    }
    if footer > 0 {
        let hint = if action {
            "↑↓ select   Enter apply   Esc back"
        } else if w < 37 {
            "←→ tabs  ↑↓ move  Enter  Esc"
        } else if w < 57 {
            "←→ tabs  ↑↓ move  Enter  Tab toggle  Esc"
        } else if current.is_some_and(|v| v.enabled(&app.settings).is_some()) {
            "←→ tabs   ↑↓ move   Enter details   Tab toggle   Esc close"
        } else {
            "←→ tabs   ↑↓ move   Enter select   Esc close"
        };
        frame.render_widget(Line::styled(fit(hint, w), muted), row(area, h - 1));
    }
    true
}
