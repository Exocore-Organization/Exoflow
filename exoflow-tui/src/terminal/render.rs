pub(super) mod details;
mod history;
mod table;
use crate::ui::{
    r#box::{outline, surface},
    dashboard::{Panel, Summary},
};
use std::{collections::HashMap, path::PathBuf};

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Clear, Padding, Paragraph, Wrap},
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::ui::mascot::{self, State};
use crate::ui::theme::{Depth, FOX_ACCENTS, FoxPalette, Theme, parse_color, resolve};

use super::{App, COMMANDS, CommandSpec, DisplayMessage, MessageRole, Picker, PickerKind, Screen};

pub const STREAMING_ENTRY_ID: u64 = u64::MAX;

#[derive(Debug, Clone)]
pub struct TranscriptRow {
    pub line: Line<'static>,
    pub entry_id: Option<u64>,
    pub entry_row: usize,
    pub selectable_start: usize,
    pub plain_text: String,
    pub plain_width: usize,
    pub hard_break_before: bool,
    pub soft_space_before: bool,
    pub is_padding: bool,
}

#[derive(Debug, Clone)]
pub struct InputVisualLine {
    pub text: String,
    pub char_start: usize,
    pub char_end: usize,
    pub is_hard_start: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TranscriptPoint {
    pub entry_id: u64,
    pub entry_row: usize,
    pub col: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TranscriptSelection {
    pub anchor: TranscriptPoint,
    pub focus: TranscriptPoint,
}

struct FoxSpriteCache {
    palette: FoxPalette,
    state: State,
    size: usize,
    text: Text<'static>,
}

struct CachedMessageRows {
    revision: u64,
    width: u16,
    theme_name: String,
    expand_all: bool,
    expanded: bool,
    rows: Vec<TranscriptRow>,
}

#[derive(Default)]
pub struct RenderCache {
    fox: Option<FoxSpriteCache>,
    messages: HashMap<u64, CachedMessageRows>,
    layout: Option<history::Key>,
    details: history::Details,
    static_rows: usize,
    pub file_suggestions: Option<(PathBuf, String, Vec<String>)>,
}

impl RenderCache {
    pub fn rows(&self) -> usize {
        self.messages.values().map(|v| v.rows.len()).sum::<usize>()
    }
    pub fn clear_messages(&mut self) {
        self.messages.clear();
        self.layout = None;
        self.details.clear();
        self.static_rows = 0;
    }

    pub fn retain_messages(&mut self, messages: &[DisplayMessage]) {
        let min_id = messages.first().map(|m| m.id).unwrap_or(u64::MAX);
        self.messages.retain(|id, _| *id >= min_id);
    }

    pub fn invalidate_file_suggestions(&mut self) {
        self.file_suggestions = None;
    }
}

pub fn draw(frame: &mut Frame<'_>, app: &mut App) {
    app.home_links.clear();
    let theme = resolve(&app.theme_name, &app.settings);
    if let Some(login) = &app.exo_login {
        draw_login(frame, login, app.discovery_in_progress(), theme);
    } else if let Some(picker) = app.picker.as_ref().filter(|p| p.kind == PickerKind::Reset) {
        let area = frame.area();
        let w = area.width.min(56);
        let h = area.height.min(12);
        let rect = Rect::new((area.width - w) / 2, (area.height - h) / 2, w, h);
        let border = outline(theme.warning).title(" Reset ExoFlow? ");
        let inner = border.inner(rect);
        frame.render_widget(border, rect);
        let warning = "This will permanently remove your conversations, username, preferences, and local application data.";
        let rows = Layout::vertical([Constraint::Min(1), Constraint::Length(2)]).split(inner);
        frame.render_widget(
            Paragraph::new(warning)
                .style(Style::default().fg(theme.text))
                .wrap(Wrap { trim: true }),
            rows[0],
        );
        let buttons = picker
            .options
            .iter()
            .enumerate()
            .map(|(i, item)| {
                Line::from(Span::styled(
                    format!("{} [{item}]", if picker.selected == i { "›" } else { " " }),
                    Style::default().fg(if i == 0 { theme.highlight } else { theme.error }),
                ))
            })
            .collect::<Vec<_>>();
        frame.render_widget(Paragraph::new(buttons), rows[1]);
    } else {
        draw_content(frame, app, theme);
    }
    if app.picker.is_some()
        || app.pending_permission.is_some()
        || app.exo_login.is_some()
        || app.is_slash_query()
        || app.native_selection
    {
        app.activity.reset_pointer();
    }
    Depth::detect().apply(frame, theme);
}
fn draw_login(
    frame: &mut Frame<'_>,
    login: &super::exo_login::Login,
    checking: bool,
    theme: Theme,
) {
    let area = frame.area();
    frame.render_widget(surface(theme.background), area);
    let width = area.width.min(58);
    let pad = u16::from(width >= 24);
    let inner = usize::from(width.saturating_sub(2 * pad)).max(1);
    let mut lines = vec![Line::styled(
        if checking {
            "ExoLlmAI · Connecting"
        } else if login.custom() {
            "Custom · API key"
        } else {
            "ExoLlmAI · API key"
        },
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    )];
    // Render the canonical address so pasted Unicode hostnames show their actual destination.
    let address = exoflow_sdk::providers::validated_endpoint(&login.base)
        .map(|url| url.to_string())
        .unwrap_or_else(|_| "Invalid provider address".into());
    // Long paths must leave room for the key and cancel controls.
    let rows = usize::from(area.height.saturating_sub(if checking { 2 } else { 5 })).max(1);
    let mut address = address.as_bytes().chunks(inner).peekable();
    for i in 0..rows {
        let Some(row) = address.next() else { break };
        let mut text = String::from_utf8_lossy(row).into_owned();
        if i + 1 == rows && address.peek().is_some() {
            text.pop();
            text.push('…');
        }
        lines.push(Line::styled(text, Style::default().fg(theme.text)));
    }
    if checking {
        lines.push(Line::styled(
            "Discovering models · Esc cancel",
            Style::default().fg(theme.muted),
        ));
    } else {
        if area.height >= 9 && lines.len() + 5 <= area.height as usize {
            lines.push(Line::default());
        }
        lines.push(Line::styled(
            compact_text(login.notice, inner),
            Style::default().fg(theme.warning),
        ));
        let field = compact_text(&format!("› {}▏", login.masked()), inner);
        lines.push(Line::styled(
            format!("{field:inner$}"),
            Style::default().bg(theme.user).fg(theme.highlight),
        ));
        lines.push(Line::styled(
            if inner >= 34 {
                "Encrypted locally after validation"
            } else {
                "Encrypted locally"
            },
            Style::default().fg(theme.muted),
        ));
        lines.push(Line::styled(
            if inner < 26 {
                "Enter · Esc cancel"
            } else if login.submitting_chat() {
                "Enter connect & send · Esc cancel"
            } else {
                "Enter connect · Esc cancel"
            },
            Style::default().fg(theme.accent),
        ));
    }
    let vpad = u16::from(lines.len() + 2 <= area.height as usize);
    let height = area.height.min(lines.len() as u16 + 2 * vpad);
    let card = Rect::new(
        (area.width - width) / 2,
        (area.height - height) / 2,
        width,
        height,
    );
    frame.render_widget(
        Paragraph::new(lines).block(surface(theme.panel).padding(Padding::symmetric(pad, vpad))),
        card,
    );
}

fn draw_content(frame: &mut Frame, app: &mut App, theme: Theme) {
    let area = frame.area();
    if app.screen == Screen::OnboardingUsername {
        draw_onboarding_username(frame, area, app, theme);
        return;
    }
    let (composer_text, cursor_chars) = app.input_and_cursor_for_render();
    let content_width = composer_content_width(area.width);
    let composer_lines = wrap_input_lines(&composer_text, content_width);
    let input_rows = composer_lines.len().clamp(1, 8) as u16;
    let composer_height = input_rows
        .saturating_add(2)
        .clamp(3, 10)
        .min(area.height.saturating_sub(6).max(1));
    let home = app.messages.is_empty() && !app.is_loading;
    let home_tab = area.height >= composer_height + 8
        && area.width >= 30
        && app
            .picker
            .as_ref()
            .is_some_and(|p| matches!(p.kind, PickerKind::Agents | PickerKind::Tasks));
    let status_height = if app.is_loading && area.height >= 13 && app.picker.is_none() {
        2
    } else {
        u16::from(
            app.native_selection
                || app.is_loading
                || !app.status.is_empty()
                || app.plugin_health.progress().is_some(),
        )
    };
    let picker_width = area.width.min(90);
    let picker_height = app
        .picker
        .as_ref()
        .map(|picker| {
            if home_tab {
                return 0;
            }
            if let Some(height) = super::plugin_view::height(picker) {
                return height;
            }
            match picker.kind {
                PickerKind::Status => return super::status::HEIGHT,
                PickerKind::Effort => return 8,
                PickerKind::Theme => return 15,
                _ => {}
            }
            if matches!(
                picker.kind,
                PickerKind::JobOutput | PickerKind::Inspect | PickerKind::Side
            ) {
                return area.height.saturating_sub(composer_height + 8);
            }
            if picker.kind == PickerKind::Question {
                return 12;
            }
            let visible = picker.options.len().min(8) as u16;
            visible.saturating_add(3).clamp(5, 11)
        })
        .unwrap_or_else(|| {
            if app.pending_permission.is_some() {
                8
            } else {
                0
            }
        })
        .min(
            area.height
                .saturating_sub(composer_height + status_height + 2),
        );
    let has_modal = app.picker.is_some() || app.pending_permission.is_some();
    let is_slash_query = app.is_slash_query();
    let slash_options = if !has_modal && is_slash_query {
        app.command_suggestions()
    } else {
        Vec::new()
    };
    let file_options = if !has_modal && !is_slash_query {
        app.composer_suggestions()
    } else {
        Default::default()
    };
    let suggestions_height = if !file_options.is_empty() {
        (file_options.len().min(4).min(u16::MAX as usize) as u16 + 1).min(
            area.height
                .saturating_sub(composer_height.saturating_add(7)),
        )
    } else {
        0
    };
    let footer_height = 1;
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),
            Constraint::Length(picker_height),
            Constraint::Length(suggestions_height),
            Constraint::Length(status_height),
            Constraint::Length(composer_height),
            Constraint::Length(footer_height),
        ])
        .split(area);

    // The dashboard owns its rows for the entire conversation. Keep a
    // minimum readable transcript when height is constrained by the picker,
    // multiple input lines or an onscreen keyboard.
    let viewport = chunks[0];
    let reserve = if home {
        0
    } else if home_tab {
        1
    } else {
        5
    };
    let room = viewport.height.saturating_sub(reserve);
    let pinned = if !home && !home_tab && (room < 4 || viewport.width < 23) {
        0
    } else {
        room
    };
    draw_home(
        frame,
        Rect {
            height: pinned,
            ..viewport
        },
        app,
        theme,
    );
    if home {
        app.last_transcript_area = Rect::default();
        app.activity.reset_pointer();
        app.render_cache.layout = None;
        app.last_transcript_rows.clear();
        app.last_transcript_max_scroll = 0;
    } else {
        let height = app.last_home_area.height;
        let transcript = Rect::new(
            viewport.x,
            viewport.y + height,
            viewport.width,
            viewport.height - height,
        );
        draw_transcript(frame, transcript, app, theme);
    }
    if let Some(picker) = &app.picker
        && !home_tab
    {
        let mut rect = chunks[1];
        if !matches!(
            picker.kind,
            PickerKind::JobOutput | PickerKind::Inspect | PickerKind::Side | PickerKind::Question
        ) {
            rect.width = picker_width;
        }
        draw_picker(frame, rect, picker, app, theme);
    }
    if suggestions_height > 0 {
        draw_suggestions(frame, chunks[2], &file_options, app, theme);
    }
    draw_composer(
        frame,
        chunks[4],
        app,
        theme,
        &composer_lines,
        cursor_chars,
        content_width,
    );
    draw_status(frame, chunks[3], app, theme);
    draw_footer(frame, chunks[5], app, theme);
    if app.pending_permission.is_some() && app.picker.is_none() {
        draw_permission(frame, area, app, theme);
    } else if !has_modal && is_slash_query {
        draw_command_palette(frame, area, chunks[4], &slash_options, app, theme);
    }
}

pub fn farewell(app: &App) -> String {
    let width = crossterm::terminal::size()
        .map(|(width, _)| usize::from(width))
        .unwrap_or(62);
    session_summary(
        app,
        width,
        app.session_started.elapsed().as_secs(),
        Depth::detect(),
    )
}

// The summary runs after leaving the alternate screen. Measure plain text
// first, then style only the markers so the resume command stays copyable.
fn session_summary(app: &App, width: usize, elapsed: u64, depth: Depth) -> String {
    use crossterm::style::Stylize;
    use ratatui::backend::IntoCrossterm;

    let theme = resolve(&app.theme_name, &app.settings);
    let tint = |label: &str, color| {
        if depth == Depth::Mono {
            label.to_owned()
        } else {
            label
                .with(depth.convert(color).into_crossterm())
                .to_string()
        }
    };
    if app.session_save_failed {
        let failure = compact_text("! Session save failed", width);
        return tint(&failure, theme.error);
    }
    let duration = match elapsed {
        0..60 => format!("{elapsed}s"),
        60..3600 => format!("{}m {:02}s", elapsed / 60, elapsed % 60),
        _ => format!(
            "{}h {:02}m {:02}s",
            elapsed / 3600,
            elapsed / 60 % 60,
            elapsed % 60
        ),
    };
    let label = ["✓ ExoFlow session saved", "✓ Session saved", "✓ Saved"]
        .into_iter()
        .find(|label| display_width(label) + 3 + duration.len() <= width)
        .unwrap_or("✓ Saved");
    let mut heading = tint(&compact_text(label, width), theme.success);
    let mut used = display_width(label);
    if used + 3 + duration.len() <= width {
        heading.push_str(&format!(" · {duration}"));
        used += 3 + duration.len();
    }
    let count = app.tools_succeeded + app.tools_failed;
    if count > 0 {
        let mut stats = format!("{count} tool{}", if count == 1 { "" } else { "s" });
        if app.tools_failed > 0 {
            stats.push_str(&format!(" · {} failed", app.tools_failed));
        }
        heading.push_str(if used + 3 + display_width(&stats) <= width {
            " · "
        } else {
            "\n"
        });
        let color = if app.tools_failed > 0 {
            theme.warning
        } else {
            theme.muted
        };
        heading.push_str(&tint(&compact_text(&stats, width), color));
    }
    // A partial ID can point to an entirely different conversation. Use
    // the picker instead when even the short alias cannot fit on one line.
    let id = &app.session_id;
    let command = if !id.starts_with('-') && "exoflow --convo ".len() + id.len() <= width {
        format!("exoflow --convo {id}")
    } else if !id.starts_with('-') && "exoflow -c ".len() + id.len() <= width {
        format!("exoflow -c {id}")
    } else {
        "exoflow --convo".to_owned()
    };
    if command.len() <= width {
        heading.push('\n');
        if "  Resume  ".len() + command.len() <= width {
            heading.push_str(&tint("  Resume  ", theme.accent));
        }
        heading.push_str(&command);
    }
    heading
}

#[derive(Clone, Copy)]
struct HomeFoxLayout {
    usable: Rect,
    info: Rect,
    fox_rect: Rect,
}

fn home_fox_layout(area: Rect, settings: &serde_json::Value) -> Option<HomeFoxLayout> {
    if area.is_empty() {
        return None;
    }
    let width = area.width.min(86);
    let height = area.height.min(if width >= 55 { 8 } else { 6 });
    let usable = Rect {
        width,
        height,
        ..area
    };
    let available = (height * 2).min(width.saturating_sub(25));
    let n = mascot::size(settings, usize::from(available)) as u16;
    let fox_rect = Rect::new(area.x + 1, area.y + (height - n / 2) / 2, n, n / 2);
    let offset = if n > 0 { n + 3 } else { 1 };
    let info = Rect::new(
        area.x + offset,
        area.y,
        width.saturating_sub(offset + 1),
        height,
    );
    Some(HomeFoxLayout {
        usable,
        info,
        fox_rect,
    })
}

fn draw_onboarding_username(frame: &mut Frame<'_>, area: Rect, app: &mut App, theme: Theme) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let card_width = area.width.saturating_sub(4).clamp(24, 58).min(area.width);
    let card_height = area.height.saturating_sub(2).clamp(7, 13).min(area.height);
    let card_x = area
        .x
        .saturating_add(area.width.saturating_sub(card_width) / 2);
    let card_y = area
        .y
        .saturating_add(area.height.saturating_sub(card_height) / 2);
    let card = Rect::new(card_x, card_y, card_width, card_height);
    let block = outline(theme.accent).title(Span::styled(
        " ExoFlow Setup ",
        Style::default()
            .fg(theme.accent)
            .add_modifier(Modifier::BOLD),
    ));
    let inner = block.inner(card);
    frame.render_widget(block, card);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    let prefix = "Enter your name › ";
    let max_input_w = (inner.width as usize).saturating_sub(prefix.chars().count() + 2);
    let (rendered_input, cursor_chars) = app.input_and_cursor_for_render();
    let shown_input = if rendered_input.chars().count() > max_input_w {
        rendered_input
            .chars()
            .rev()
            .take(max_input_w)
            .collect::<String>()
            .chars()
            .rev()
            .collect::<String>()
    } else {
        rendered_input.clone()
    };
    let lines = vec![
        Line::from(Span::styled(
            " Welcome to ExoFlow!",
            Style::default()
                .fg(theme.success)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            if app.status.is_empty() {
                " Choose a display name."
            } else {
                &app.status
            },
            Style::default().fg(theme.muted),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled(
                format!(" {prefix}"),
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(shown_input, Style::default().fg(theme.text)),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            " Enter confirms · Esc exits",
            Style::default().fg(theme.muted),
        )),
    ];
    frame.render_widget(Paragraph::new(Text::from(lines)), inner);

    let cursor_offset = cursor_chars.min(max_input_w);
    let cursor_x = inner
        .x
        .saturating_add(1 + prefix.chars().count() as u16 + cursor_offset as u16)
        .min(inner.right().saturating_sub(1));
    let cursor_y = inner
        .y
        .saturating_add(3)
        .min(inner.bottom().saturating_sub(1));
    frame.set_cursor_position((cursor_x, cursor_y));
}

fn visual_state(app: &App) -> State {
    if !app.focused {
        State::Sleeping
    } else if app.pending_permission.is_some() || app.pending_question_reply.is_some() {
        State::Warning
    } else if app.is_loading {
        if app.streaming.is_empty() {
            State::Thinking
        } else {
            State::Working
        }
    } else if app
        .messages
        .last()
        .is_some_and(|m| m.role == MessageRole::Error)
    {
        State::Error
    } else if !app.last_run_label.is_empty() {
        State::Success
    } else {
        State::Idle
    }
}

impl App {
    pub(super) fn follow_home_link(&mut self, x: u16, y: u16) -> bool {
        if self.pending_permission.is_some()
            || self.native_selection
            || self.is_slash_query()
            || self
                .picker
                .as_ref()
                .is_some_and(|p| !matches!(p.kind, PickerKind::Tasks | PickerKind::Agents))
        {
            return false;
        }
        let Some(&(_, command)) = self
            .home_links
            .iter()
            .find(|(area, _)| area.contains((x, y).into()))
        else {
            return false;
        };
        self.home_selection = None;
        self.home_drag_anchor = None;
        self.picker = None;
        if !command.is_empty() {
            self.handle_command(command);
        }
        true
    }
}

fn draw_home(frame: &mut Frame<'_>, area: Rect, app: &mut App, theme: Theme) {
    let Some(layout) = home_fox_layout(area, &app.settings) else {
        app.last_home_area = Rect::default();
        app.home_lines_snapshot.clear();
        return;
    };
    let usable = layout.usable;
    app.last_home_area = usable;
    frame.render_widget(surface(theme.panel), usable);
    let n = usize::from(layout.fox_rect.width);
    if n > 0 {
        let palette = FoxPalette::brand(
            app.fox_color_index
                .checked_sub(1)
                .and_then(|i| FOX_ACCENTS.get(i as usize))
                .map(|v| parse_color(v)),
        );
        let state = visual_state(app);
        if !app
            .render_cache
            .fox
            .as_ref()
            .is_some_and(|c| c.size == n && c.palette == palette && c.state == state)
        {
            app.render_cache.fox = Some(FoxSpriteCache {
                palette,
                state,
                size: n,
                text: mascot::render(n, palette, state, Depth::detect() == Depth::Mono),
            });
        }
        if let Some(c) = &app.render_cache.fox {
            frame.render_widget(&c.text, layout.fox_rect);
        }
    }
    let panel = app.picker.as_ref().and_then(|p| match p.kind {
        PickerKind::Agents | PickerKind::Tasks => Some(Panel {
            tab: if p.kind == PickerKind::Agents { 1 } else { 2 },
            entries: &p.options,
            selected: p.selected,
            hint: if p.kind == PickerKind::Tasks && app.tasks.is_empty() {
                "Enter add · Esc back"
            } else if p.kind == PickerKind::Tasks {
                if layout.info.width >= 41 {
                    "↑↓ select · Enter change status · Esc back"
                } else {
                    "Enter change status"
                }
            } else if app.workers.is_empty() {
                if layout.info.width >= 25 {
                    "Enter settings · Esc back"
                } else {
                    "Enter settings"
                }
            } else if layout.info.width < 33 {
                "↑↓ move · Enter open"
            } else {
                "↑↓ select · Enter open · Esc back"
            },
        }),
        _ => None,
    });
    Summary {
        model: app
            .model_label
            .as_deref()
            .unwrap_or_else(|| display_model(&app.model)),
        path: display_path(&app.cwd),
        context: app.context_percent,
        user: &app.username,
        tokens: app.usage.label(),
        tasks: app.tasks.progress(),
    }
    .draw(frame, layout.info, theme, panel, &mut app.home_links);
    // Snapshot home text rows for clean selection & copy without touching the fox or layout.
    let buf = frame.buffer_mut();
    app.home_lines_snapshot = (usable.y..usable.bottom())
        .map(|y| {
            let mut row = String::with_capacity(usable.width as usize);
            for x in usable.x..usable.right() {
                if let Some(cell) = buf.cell((x, y)) {
                    let sym = cell.symbol();
                    if sym.is_empty() {
                        continue;
                    }
                    row.push_str(sym);
                }
            }
            row
        })
        .collect();

    if let Some((p1, p2)) = app.home_selection
        && p1 != p2
    {
        let (start, end) = if (p1.1, p1.0) <= (p2.1, p2.0) {
            (p1, p2)
        } else {
            (p2, p1)
        };
        for y in start.1.max(usable.y)..=end.1.min(usable.bottom().saturating_sub(1)) {
            let x_start = if y == start.1 {
                start.0.max(usable.x)
            } else {
                usable.x
            };
            let x_end = if y == end.1 {
                end.0.min(usable.right())
            } else {
                usable.right()
            };
            for x in x_start..x_end {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_style(cell.style().add_modifier(Modifier::REVERSED));
                }
            }
        }
    }
}

#[cfg(test)]
pub fn fox_bounds(area: Rect, app: &App) -> Rect {
    home_fox_layout(area, &app.settings).map_or_else(Rect::default, |layout| layout.fox_rect)
}

fn draw_transcript(frame: &mut Frame<'_>, area: Rect, app: &mut App, theme: Theme) {
    app.last_transcript_area = area;
    if area.width == 0 || area.height == 0 {
        app.activity.reset_pointer();
        app.render_cache.layout = None;
        app.last_transcript_rows.clear();
        app.last_transcript_max_scroll = 0;
        return;
    }

    let theme = crate::ui::theme::transcript(&app.theme_name, theme);
    frame.render_widget(surface(theme.background), area);
    let scroll = history::layout(app, area, theme);
    let rows = &app.last_transcript_rows;
    let visible_end = (scroll + area.height as usize).min(rows.len());

    let visible_lines = rows[scroll..visible_end]
        .iter()
        .map(|row| row.line.clone())
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(Text::from(visible_lines)), area);

    if let Some(sel) = app.transcript_selection {
        if let Some(((start_row, start_col), (end_row, end_col))) =
            resolve_transcript_selection(rows, sel)
        {
            let buf = frame.buffer_mut();
            let vis_start = start_row.max(scroll);
            let vis_end = end_row.min(visible_end.saturating_sub(1));
            if vis_start <= vis_end && visible_end > scroll {
                for (row_idx, row) in rows.iter().enumerate().take(vis_end + 1).skip(vis_start) {
                    if row.is_padding {
                        continue;
                    }
                    let y = area.y + (row_idx - scroll) as u16;
                    let c_start = if row_idx == start_row { start_col } else { 0 };
                    let c_end = if row_idx == end_row {
                        end_col
                    } else {
                        row.plain_width
                    };
                    let x0 = area.x + (row.selectable_start + c_start) as u16;
                    let x1 = if row.plain_width == 0 && start_row != end_row {
                        (x0 + 1).min(area.right())
                    } else {
                        area.x + (row.selectable_start + c_end) as u16
                    };
                    for x in x0.max(area.x)..x1.min(area.right()) {
                        if let Some(cell) = buf.cell_mut((x, y)) {
                            cell.set_style(cell.style().add_modifier(Modifier::REVERSED));
                        }
                    }
                }
            }
        } else {
            app.transcript_selection = None;
        }
    }
}

fn draw_permission(frame: &mut Frame<'_>, area: Rect, app: &mut App, theme: Theme) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let width = area.width.saturating_sub(4).clamp(1, 88);
    let height = area.height.min(15);
    let card = Rect::new(
        area.x.saturating_add(area.width.saturating_sub(width) / 2),
        area.y
            .saturating_add(area.height.saturating_sub(height) / 2),
        width,
        height,
    );
    frame.render_widget(Clear, card);
    let block = outline(theme.warning).title(Span::styled(
        " Allow this action? ",
        Style::default()
            .fg(theme.warning)
            .add_modifier(Modifier::BOLD),
    ));
    let inner = block.inner(card);
    frame.render_widget(block, card);
    let content = app.pending_permission.as_deref().unwrap_or_default();
    if inner.is_empty() {
        return;
    }
    let body_height = inner.height.saturating_sub(1);
    let limit = usize::from(inner.width);
    let mut rows = Vec::new();
    for (index, line) in content.lines().enumerate() {
        let style = if index == 0 {
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD)
        } else if line.starts_with('$') {
            Style::default().fg(theme.accent)
        } else {
            Style::default().fg(theme.text)
        };
        for part in wrap_input_lines(line, limit) {
            rows.push(Line::from(Span::styled(part.text, style)));
        }
    }
    let max = rows.len().saturating_sub(usize::from(body_height));
    app.permission_scroll = app
        .permission_scroll
        .min(u16::try_from(max).unwrap_or(u16::MAX));
    let offset = usize::from(app.permission_scroll);
    let more = max > offset;
    frame.render_widget(
        Paragraph::new(rows).scroll((app.permission_scroll, 0)),
        Rect {
            height: body_height,
            ..inner
        },
    );
    let selection = match (app.permission_allow, limit >= 24) {
        (true, true) => "› Allow (Y)    Deny (N)",
        (false, true) => "  Allow (Y)  › Deny (N)",
        (true, false) => "› Y   N",
        _ => "  Y › N",
    };
    let indicator = if more { "↓" } else { "↑" };
    let hint = if max == 0 {
        String::new()
    } else if limit >= 43 {
        format!("   ↑↓ scroll · {indicator}")
    } else {
        format!(" {indicator}")
    };
    frame.render_widget(
        Paragraph::new(format!("{selection}{hint}")).style(
            Style::default()
                .fg(theme.warning)
                .add_modifier(Modifier::BOLD),
        ),
        Rect::new(inner.x, inner.y + body_height, inner.width, 1),
    );
}

fn draw_command_palette(
    frame: &mut Frame<'_>,
    root_area: Rect,
    composer_area: Rect,
    options: &[&CommandSpec],
    app: &App,
    theme: Theme,
) {
    let available_above = composer_area.y.saturating_sub(root_area.y);
    if available_above < 4 || root_area.width < 16 {
        return;
    }

    let margin_x: u16 = if root_area.width >= 6 { 1 } else { 0 };
    let popup_width = root_area
        .width
        .saturating_sub(margin_x * 2)
        .clamp(16, 68)
        .min(root_area.width);
    let popup_x = root_area
        .x
        .saturating_add(margin_x)
        .min(root_area.right().saturating_sub(popup_width));

    let popup_height = if options.is_empty() {
        4u16.min(available_above)
    } else {
        let max_visible = (available_above.saturating_sub(4) as usize).clamp(1, 8);
        let visible_rows = options.len().min(max_visible) as u16;
        visible_rows.saturating_add(4).min(available_above)
    };
    let popup_y = composer_area.y.saturating_sub(popup_height);
    let area = Rect::new(popup_x, popup_y, popup_width, popup_height);

    frame.render_widget(Clear, area);

    let max_query_w = area.width.saturating_sub(16) as usize;
    let query_text = compact_text(&app.input, max_query_w.max(1));
    let query_color = if options.is_empty() {
        theme.warning
    } else {
        theme.accent
    };
    let block = outline(theme.accent)
        .title_top(
            Line::from(Span::styled(
                "─ Commands ",
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ))
            .left_aligned(),
        )
        .title_top(
            Line::from(Span::styled(
                format!(" {query_text} "),
                Style::default()
                    .fg(query_color)
                    .add_modifier(Modifier::BOLD),
            ))
            .right_aligned(),
        );
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.height == 0 || inner.width == 0 {
        return;
    }

    if options.is_empty() {
        let lines = vec![
            Line::from(Span::styled(
                "   No matching commands.",
                Style::default().fg(theme.text),
            )),
            Line::from(Span::styled(
                "   Pressing Enter will not send to the model.",
                Style::default().fg(theme.muted),
            )),
        ];
        frame.render_widget(
            Paragraph::new(Text::from(lines)).wrap(Wrap { trim: false }),
            inner,
        );
        return;
    }

    if inner.height < 3 {
        return;
    }
    let visible_rows = inner.height.saturating_sub(2) as usize;
    let list_area = Rect::new(inner.x, inner.y, inner.width, visible_rows as u16);
    let sep_y = inner.y.saturating_add(visible_rows as u16);
    let footer_area = Rect::new(inner.x, sep_y.saturating_add(1), inner.width, 1);

    let selected = app.suggestion_selected.min(options.len().saturating_sub(1));
    let scroll = selected.saturating_sub(visible_rows.saturating_sub(1));
    let inner_w = inner.width as usize;
    let name_col_w = 12usize.min(inner_w.saturating_sub(4));
    let show_tags = inner_w >= 36;

    let rows: Vec<Line<'static>> = options
        .iter()
        .enumerate()
        .skip(scroll)
        .take(visible_rows)
        .map(|(idx, spec)| {
            let is_selected = idx == selected;
            let row_bg = if is_selected {
                theme.panel
            } else {
                Color::Reset
            };
            let mut spans = Vec::new();
            if is_selected {
                spans.push(Span::styled(" ", Style::default().bg(row_bg)));
                spans.push(Span::styled(
                    "▏",
                    Style::default().fg(theme.accent).bg(row_bg),
                ));
                spans.push(Span::styled(" ", Style::default().bg(row_bg)));
            } else {
                spans.push(Span::styled("   ", Style::default().bg(row_bg)));
            }

            let name_text = format!("{:<width$}", spec.name, width = name_col_w);
            let name_style = if is_selected {
                Style::default()
                    .fg(theme.accent)
                    .bg(row_bg)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text).bg(row_bg)
            };
            spans.push(Span::styled(name_text, name_style));

            let tag = if show_tags {
                Some(format!("[{}]", spec.category))
            } else {
                None
            };
            let tag_w = tag.as_ref().map_or(0, |t| display_width(t) + 2);
            let desc_avail = inner_w.saturating_sub(3 + name_col_w + tag_w);
            let desc = compact_text(spec.description, desc_avail);
            let desc_pad = desc_avail.saturating_sub(display_width(&desc));
            let desc_style = if is_selected {
                Style::default().fg(theme.text).bg(row_bg)
            } else {
                Style::default().fg(theme.muted).bg(row_bg)
            };
            spans.push(Span::styled(
                format!("{desc}{}", " ".repeat(desc_pad)),
                desc_style,
            ));

            if let Some(tag_str) = tag {
                spans.push(Span::styled(" ", Style::default().bg(row_bg)));
                spans.push(Span::styled(
                    tag_str,
                    Style::default().fg(theme.muted).bg(row_bg),
                ));
                spans.push(Span::styled(" ", Style::default().bg(row_bg)));
            }

            Line::from(spans)
        })
        .collect();
    frame.render_widget(Paragraph::new(Text::from(rows)), list_area);

    let buf = frame.buffer_mut();
    let sep_style = Style::default().fg(theme.accent);
    if let Some(cell) = buf.cell_mut((area.x, sep_y)) {
        cell.set_symbol("├").set_style(sep_style);
    }
    for x in (area.x + 1)..area.right().saturating_sub(1) {
        if let Some(cell) = buf.cell_mut((x, sep_y)) {
            cell.set_symbol("─").set_style(sep_style);
        }
    }
    if let Some(cell) = buf.cell_mut((area.right().saturating_sub(1), sep_y)) {
        cell.set_symbol("┤").set_style(sep_style);
    }

    let count_text = format!("{}/{} ", options.len(), COMMANDS.len());
    let count_w = display_width(&count_text);
    let hint = [
        " ↑↓ move · Tab/Enter complete · Esc close",
        " ↑↓ · Tab/Enter · Esc",
        " ↑↓ · Enter · Esc",
    ]
    .into_iter()
    .find(|candidate| inner_w > display_width(candidate) + count_w)
    .unwrap_or("");
    let gap = inner_w.saturating_sub(display_width(hint) + count_w);
    let footer_line = Line::from(vec![
        Span::styled(hint, Style::default().fg(theme.muted)),
        Span::raw(" ".repeat(gap)),
        Span::styled(
            count_text,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
    ]);
    frame.render_widget(Paragraph::new(footer_line), footer_area);
}

fn draw_mentions(frame: &mut Frame<'_>, area: Rect, app: &App, theme: Theme, count: usize) {
    use crate::ui::{r#box::fit, theme::contrast_ink};

    let width = usize::from(area.width);
    let selected = app.suggestion_selected.min(count.saturating_sub(1));
    let height = usize::from(area.height);
    let rows = height.saturating_sub(1).max(1);
    let start = (selected + 1).saturating_sub(rows);
    let name_width = app
        .mention_picker
        .visible()
        .skip(start)
        .take(rows)
        .map(|v| v.name.width() + 1)
        .max()
        .unwrap_or(1)
        .min(if width >= 32 {
            (width / 2).min(24)
        } else {
            width.saturating_sub(2)
        });
    let mut lines = Vec::with_capacity(height);
    for (index, entry) in app
        .mention_picker
        .visible()
        .enumerate()
        .skip(start)
        .take(rows)
    {
        let active = index == selected;
        let kind = if name_width + entry.kind.width() + 5 <= width {
            entry.kind
        } else {
            ""
        };
        let remaining = width.saturating_sub(2 + name_width + kind.width());
        let description = if remaining >= 9 {
            fit(&entry.description, remaining - 3)
        } else {
            String::new()
        };
        let name = fit(&format!("@{}", entry.name), name_width);
        let pad =
            name_width.saturating_sub(name.width()) + usize::from(!description.is_empty()) * 2;
        let gap = width.saturating_sub(2 + name.width() + pad + description.width() + kind.width());
        let secondary = if active {
            Style::default()
        } else {
            Style::default().fg(theme.muted)
        };
        let row = Line::from(vec![
            Span::raw(if active { "› " } else { "  " }),
            Span::raw(name),
            Span::raw(" ".repeat(pad)),
            Span::styled(description, secondary),
            Span::raw(" ".repeat(gap)),
            Span::raw(kind),
        ]);
        lines.push(row.style(if active {
            Style::default()
                .fg(contrast_ink(theme.accent))
                .bg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.text)
        }));
    }
    if height > 1 {
        let hint = [
            " ↑↓ move · Tab/Enter complete · Esc close",
            " ↑↓ Tab/Enter complete · Esc",
            " ↑↓ Tab · Esc",
        ]
        .into_iter()
        .find(|hint| hint.width() <= width)
        .unwrap_or("");
        lines.push(Line::styled(hint, Style::default().fg(theme.muted)));
    }
    frame.render_widget(
        Paragraph::new(Text::from(lines)).block(surface(theme.panel)),
        area,
    );
}

fn draw_suggestions(
    frame: &mut Frame<'_>,
    area: Rect,
    options: &super::mentions::Suggestions,
    app: &App,
    theme: Theme,
) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    frame.render_widget(Clear, area);
    let options = match options {
        super::mentions::Suggestions::Files(files) => files,
        super::mentions::Suggestions::Mentions(count) => {
            return draw_mentions(frame, area, app, theme, *count);
        }
    };
    let selected = app.suggestion_selected.min(options.len().saturating_sub(1));
    let lines = std::iter::once(Line::from(Span::styled(
        "#folder  ↑↓ select · Tab complete",
        Style::default().fg(theme.muted),
    )))
    .chain(
        options
            .iter()
            .enumerate()
            .skip((selected + 1).saturating_sub(area.height.saturating_sub(1) as usize))
            .take(area.height.saturating_sub(1) as usize)
            .map(|(index, option)| {
                Line::from(Span::styled(
                    format!(
                        " {} {}",
                        if index == selected { "›" } else { " " },
                        compact_text(option, area.width.saturating_sub(3) as usize)
                    ),
                    Style::default()
                        .fg(if index == selected {
                            theme.accent
                        } else {
                            theme.text
                        })
                        .add_modifier(if index == selected {
                            Modifier::BOLD
                        } else {
                            Modifier::empty()
                        }),
                ))
            }),
    )
    .collect::<Vec<_>>();
    frame.render_widget(
        Paragraph::new(Text::from(lines)).block(surface(theme.panel)),
        area,
    );
}

fn sanitize_user_text(text: &str) -> String {
    let chars = text.chars().collect::<Vec<_>>();
    let mut cleaned = String::with_capacity(text.len());
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if ch == '\x1b' {
            index += 1;
            match chars.get(index) {
                Some('[') => {
                    index += 1;
                    while index < chars.len() {
                        let final_byte = ('@'..='~').contains(&chars[index]);
                        index += 1;
                        if final_byte {
                            break;
                        }
                    }
                }
                Some(']') => {
                    index += 1;
                    while index < chars.len() {
                        if chars[index] == '\x07' {
                            index += 1;
                            break;
                        }
                        if chars[index] == '\x1b' && chars.get(index + 1) == Some(&'\\') {
                            index += 2;
                            break;
                        }
                        index += 1;
                    }
                }
                Some(_) => index += 1,
                None => break,
            }
            continue;
        }
        if ch == '\r' {
            index += 1;
            continue;
        }
        if ch == '\t' {
            cleaned.push_str("  ");
        } else if ch == '\n' || !ch.is_control() {
            cleaned.push(ch);
        }
        index += 1;
    }
    cleaned
}

fn build_user_bubble_rows(
    message: &DisplayMessage,
    theme: Theme,
    max_width: usize,
) -> Vec<TranscriptRow> {
    let max_width = max_width.max(1);
    let (has_accent, left_pad, right_pad) = if max_width >= 6 {
        (true, 2usize, 2usize)
    } else if max_width >= 3 {
        (true, 1usize, 1usize)
    } else {
        (false, 0usize, 0usize)
    };
    let max_content_width = max_width.saturating_sub(left_pad + right_pad).max(1);
    let cleaned = sanitize_user_text(&message.text);
    let mut wrapped = Vec::new();
    for raw_line in cleaned.split('\n') {
        wrapped.extend(wrap_plain_line(raw_line, max_content_width));
    }
    if wrapped.is_empty() {
        wrapped.push(WrappedPlain {
            text: String::new(),
            width: 0,
            hard_break_before: true,
            soft_space_before: false,
        });
    }
    let bubble_width = max_width;

    let make_padding_row = |entry_row: usize| {
        let mut spans = Vec::new();
        if has_accent && bubble_width > 0 {
            spans.push(Span::styled(
                "▏",
                Style::default().fg(theme.accent).bg(theme.user),
            ));
            if bubble_width > 1 {
                spans.push(Span::styled(
                    " ".repeat(bubble_width - 1),
                    Style::default().bg(theme.user),
                ));
            }
        } else {
            spans.push(Span::styled(
                " ".repeat(bubble_width),
                Style::default().bg(theme.user),
            ));
        }
        TranscriptRow {
            line: Line::from(spans),
            entry_id: Some(message.id),
            entry_row,
            selectable_start: left_pad,
            plain_text: String::new(),
            plain_width: 0,
            hard_break_before: false,
            soft_space_before: false,
            is_padding: true,
        }
    };

    let mut rows = Vec::with_capacity(wrapped.len() + 2);
    rows.push(make_padding_row(0));
    for (idx, part) in wrapped.into_iter().enumerate() {
        let mut spans = Vec::new();
        if left_pad >= 2 {
            spans.push(Span::styled(
                "▏",
                Style::default().fg(theme.accent).bg(theme.user),
            ));
            spans.push(Span::styled(" ", Style::default().bg(theme.user)));
        } else if left_pad == 1 {
            spans.push(Span::styled(
                "▏",
                Style::default().fg(theme.accent).bg(theme.user),
            ));
        }
        spans.push(Span::styled(
            part.text.clone(),
            Style::default().fg(theme.text).bg(theme.user),
        ));
        let fill = bubble_width.saturating_sub(left_pad + part.width);
        if fill > 0 {
            spans.push(Span::styled(
                " ".repeat(fill),
                Style::default().bg(theme.user),
            ));
        }
        rows.push(TranscriptRow {
            line: Line::from(spans),
            entry_id: Some(message.id),
            entry_row: idx + 1,
            selectable_start: left_pad,
            plain_width: part.width,
            plain_text: part.text,
            hard_break_before: if idx == 0 {
                true
            } else {
                part.hard_break_before
            },
            soft_space_before: if idx == 0 {
                false
            } else {
                part.soft_space_before
            },
            is_padding: false,
        });
    }
    rows.push(make_padding_row(rows.len()));
    rows
}

fn build_message_rows(
    message: &DisplayMessage,
    theme: Theme,
    expand_all: bool,
    width: usize,
) -> Vec<TranscriptRow> {
    if message.role == MessageRole::User {
        return build_user_bubble_rows(message, theme, width);
    }
    let raw_lines = message_lines(message, theme, expand_all, width);
    let mut rows = Vec::new();
    for raw in raw_lines {
        for wrapped in wrap_styled_line(&raw, width) {
            let entry_row = rows.len();
            rows.push(TranscriptRow {
                line: wrapped.line,
                entry_id: Some(message.id),
                entry_row,
                selectable_start: 0,
                plain_width: wrapped.width,
                plain_text: wrapped.plain,
                hard_break_before: wrapped.hard_break_before,
                soft_space_before: wrapped.soft_space_before,
                is_padding: false,
            });
        }
    }
    rows
}

fn message_lines(
    message: &DisplayMessage,
    theme: Theme,
    expand_all: bool,
    width: usize,
) -> Vec<Line<'static>> {
    match message.role {
        MessageRole::User => Vec::new(),
        MessageRole::Assistant => markdown_lines(&message.text, theme, width, false),
        MessageRole::Tool | MessageRole::Error => {
            let lower_label = message.label.to_ascii_lowercase();
            let is_shell = lower_label == "shell"
                || lower_label == "bash"
                || lower_label.ends_with(".shell")
                || lower_label.ends_with(".bash");
            let is_read = lower_label == "read"
                || lower_label == "file_read"
                || lower_label.ends_with(".read")
                || lower_label.ends_with(".file_read");
            let is_diff = lower_label.contains("diff");
            let is_code = lower_label == "code" || lower_label.ends_with(".code");
            let file_path = message.tool_path.as_deref();
            let command = message.tool_command.as_deref();
            // Detect the box card on the raw (control-stripped) text. Shell
            // sanitization escapes non-ASCII, which would otherwise mangle the
            // Unicode borders, so it is only applied to the fallback path.
            let card_content = strip_terminal_controls(&message.text);
            let is_write = lower_label == "write"
                || lower_label == "create"
                || lower_label == "modify"
                || lower_label.ends_with(".write")
                || lower_label.ends_with(".create")
                || lower_label.ends_with(".modify");
            if card_content.starts_with('┌') {
                return boxed_tool_panel_lines(
                    &card_content,
                    message,
                    theme,
                    expand_all,
                    width,
                    is_read || is_write || is_code,
                    is_shell,
                );
            }
            let lang = message
                .tool_language
                .as_deref()
                .or_else(|| file_path.and_then(|p| std::path::Path::new(p).extension()?.to_str()))
                .unwrap_or("");
            let is_diff = is_diff || is_write || lower_label == "edit";
            let label = exoflow_sdk::tools::wire_name(&message.label);
            let error = message.role == MessageRole::Error;
            let mut title = Line::from(vec![
                Span::styled(
                    if error { "× " } else { "◆ " },
                    Style::default().fg(if error { theme.error } else { theme.accent }),
                ),
                Span::styled(
                    strip_terminal_controls(label),
                    Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
                ),
            ]);
            if let Some(p) = command.or(file_path) {
                title.push_span(Span::styled(
                    format!(
                        "  {}",
                        compact_text(
                            p,
                            if expand_all {
                                1024
                            } else {
                                width.saturating_sub(title.width() + 2)
                            }
                        )
                    ),
                    Style::default().fg(theme.muted),
                ));
            }
            if is_diff {
                let (added, removed) = crate::ui::diff::stats(&card_content);
                if added + removed > 0 {
                    title.push_span(Span::styled(
                        format!("  +{added}"),
                        Style::default().fg(theme.success),
                    ));
                    title.push_span(Span::styled(
                        format!("  -{removed}"),
                        Style::default().fg(theme.error),
                    ));
                }
            }
            let mut rows = vec![title];
            let expanded = message.expanded || expand_all;
            let count = card_content.lines().count();
            let visible = if expanded {
                count
            } else {
                count.min(if error { 6 } else { 4 })
            };
            for (i, row) in card_content.lines().take(visible).enumerate() {
                let mut line = Line::from("  ");
                if let Some((prefix, code)) = parse_numbered_body(row) {
                    line.push_span(Span::styled(
                        prefix.trim_start().to_string(),
                        Style::default().fg(theme.muted),
                    ));
                    line.spans.extend(highlight_code_line(&code, lang, theme));
                } else if is_code {
                    line.push_span(Span::styled(
                        format!("{:>4} │ ", i + 1),
                        Style::default().fg(theme.muted),
                    ));
                    line.spans.extend(highlight_code_line(row, lang, theme));
                } else {
                    let tint = if is_diff {
                        diff_line_color(row, theme)
                    } else if error {
                        theme.error
                    } else if i == 0 {
                        theme.highlight
                    } else {
                        theme.text
                    };
                    let value = if expanded {
                        row.to_string()
                    } else {
                        compact_text(row, width.saturating_sub(2))
                    };
                    line.push_span(Span::styled(value, Style::default().fg(tint)));
                }
                rows.push(line);
            }
            if count > visible || expanded || card_content.lines().any(|l| l.width() + 2 > width) {
                rows.push(Line::from(Span::styled(
                    if expanded {
                        "  Ctrl+O collapse".into()
                    } else {
                        format!("  Ctrl+O expand · {count} lines")
                    },
                    Style::default().fg(theme.muted),
                )));
            }
            rows
        }
        MessageRole::Info
            if message.label.starts_with("Agent team #")
                && message.text.starts_with("## Agent team ·") =>
        {
            let first = message
                .text
                .lines()
                .next()
                .unwrap_or_default()
                .trim_start_matches("## ");
            vec![Line::styled(
                crate::ui::r#box::fit(&format!("{first}  /subagents"), width),
                Style::default().fg(theme.muted),
            )]
        }
        MessageRole::Info => markdown_lines(&message.text, theme, width, false)
            .into_iter()
            .map(|line| {
                Line::from(Span::styled(
                    line.to_string(),
                    Style::default().fg(theme.muted),
                ))
            })
            .collect(),
    }
}

use crate::ui::diff::line_color as diff_line_color;
const CARD_MIN_WIDTH: usize = 24;
const CARD_MAX_WIDTH: usize = 120;
const CARD_HINT: &str = " (Ctrl+O) ";

fn card_width(width: usize) -> usize {
    width.clamp(CARD_MIN_WIDTH, CARD_MAX_WIDTH)
}

fn truncate_card_text(text: &str, width: usize) -> String {
    if display_width(text) <= width {
        return text.to_owned();
    }
    let mut output = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let ch_width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + ch_width > width.saturating_sub(1) {
            break;
        }
        output.push(ch);
        used += ch_width;
    }
    output.push('…');
    output
}

fn wrap_card_text(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    if text.is_empty() {
        return vec![String::new()];
    }
    let mut rows = Vec::new();
    let mut current = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let ch_width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + ch_width > width && !current.is_empty() {
            rows.push(std::mem::take(&mut current));
            used = 0;
        }
        current.push(ch);
        used += ch_width;
    }
    rows.push(current);
    rows
}

fn card_top_line(title: &str, total: usize, theme: Theme) -> Line<'static> {
    let prefix = "┌─ ";
    let suffix = "─┐";
    let fixed = display_width(prefix) + display_width(CARD_HINT) + display_width(suffix) + 1;
    // Reserve at least one rail dash after the title.
    let available = total.saturating_sub(fixed + 1).max(1);
    let title = truncate_card_text(title, available);
    let used = display_width(prefix)
        + display_width(&title)
        + 1
        + display_width(CARD_HINT)
        + display_width(suffix);
    let fill = total.saturating_sub(used).max(1);
    Line::from(vec![
        Span::styled(prefix, Style::default().fg(theme.accent)),
        Span::styled(
            title,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(" ", Style::default().fg(theme.accent)),
        Span::styled("─".repeat(fill), Style::default().fg(theme.muted)),
        Span::styled(CARD_HINT, Style::default().fg(theme.muted)),
        Span::styled(suffix, Style::default().fg(theme.accent)),
    ])
}

fn push_card_row(
    output: &mut Vec<Line<'static>>,
    segments: Vec<Span<'static>>,
    inner: usize,
    theme: Theme,
) {
    let used = segments
        .iter()
        .map(|span| display_width(&span.content))
        .sum::<usize>();
    let mut spans = Vec::with_capacity(segments.len() + 4);
    spans.push(Span::styled("│", Style::default().fg(theme.muted)));
    spans.push(Span::raw(" "));
    spans.extend(segments);
    if used < inner {
        spans.push(Span::raw(" ".repeat(inner - used)));
    }
    spans.push(Span::raw(" "));
    spans.push(Span::styled("│", Style::default().fg(theme.muted)));
    output.push(Line::from(spans));
}

fn card_bottom_line(total: usize, theme: Theme) -> Line<'static> {
    Line::from(Span::styled(
        format!("└{}┘", "─".repeat(total.saturating_sub(2))),
        Style::default().fg(theme.accent),
    ))
}

#[cfg(test)]
fn synthesize_card(title: &str, summary: &str, body: &str, total: usize) -> String {
    let inner = total.saturating_sub(4).max(1);
    let pad = |text: &str| -> String {
        let text = truncate_card_text(text, inner);
        format!(
            "│ {}{} │",
            text,
            " ".repeat(inner.saturating_sub(display_width(&text)))
        )
    };
    let mut rows = Vec::new();
    let prefix = "┌─ ";
    let suffix = "─┐";
    let fixed = display_width(prefix) + display_width(CARD_HINT) + display_width(suffix) + 1;
    let title = truncate_card_text(title, total.saturating_sub(fixed + 1).max(1));
    let used = display_width(prefix)
        + display_width(&title)
        + 1
        + display_width(CARD_HINT)
        + display_width(suffix);
    rows.push(format!(
        "{prefix}{title} {}{CARD_HINT}{suffix}",
        "─".repeat(total.saturating_sub(used).max(1))
    ));
    rows.push(pad(summary));
    rows.push(pad(""));
    for line in body.lines() {
        for part in wrap_card_text(line, inner) {
            rows.push(pad(&part));
        }
    }
    rows.push(format!("└{}┘", "─".repeat(total.saturating_sub(2))));
    rows.join("\n")
}

fn strip_card_row(row: &str) -> String {
    let row = row.strip_prefix('│').unwrap_or(row);
    let row = row.strip_suffix('│').unwrap_or(row);
    let row = row.strip_prefix(' ').unwrap_or(row);
    row.trim_end().to_owned()
}

fn parse_numbered_body(text: &str) -> Option<(String, String)> {
    let indent = text.len() - text.trim_start().len();
    let trimmed = text.trim_start();
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let after = trimmed[digits..].trim_start();
    let rest = after
        .strip_prefix('│')
        .or_else(|| after.strip_prefix('|'))?;
    let code = rest.strip_prefix(' ').unwrap_or(rest);
    let number_width = 5.max(digits);
    let prefix = format!(
        "{}{:>width$} │ ",
        " ".repeat(indent),
        &trimmed[..digits],
        width = number_width
    );
    Some((prefix, code.to_owned()))
}

fn plain_body_spans(text: &str, theme: Theme, color: Color) -> Vec<Span<'static>> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut current = String::new();
    let mut current_muted = None::<bool>;
    let flush = |spans: &mut Vec<Span<'static>>, current: &mut String, muted: Option<bool>| {
        if current.is_empty() {
            return;
        }
        let style = if muted.unwrap_or(false) {
            Style::default().fg(theme.muted)
        } else {
            Style::default().fg(color)
        };
        spans.push(Span::styled(std::mem::take(current), style));
    };
    for ch in text.chars() {
        let muted = matches!(ch, '│' | '├' | '└' | '─' | '▸' | '•');
        if current_muted != Some(muted) {
            flush(&mut spans, &mut current, current_muted);
            current_muted = Some(muted);
        }
        current.push(ch);
    }
    flush(&mut spans, &mut current, current_muted);
    if text.starts_with('▸') {
        // Grep group headers are more useful with an accent tint.
        return spans
            .into_iter()
            .map(|span| {
                if span.content.starts_with('▸') {
                    Span::styled(
                        span.content.into_owned(),
                        Style::default()
                            .fg(theme.accent)
                            .add_modifier(Modifier::BOLD),
                    )
                } else {
                    span
                }
            })
            .collect();
    }
    spans
}

fn boxed_tool_panel_lines(
    content: &str,
    message: &DisplayMessage,
    theme: Theme,
    expand_all: bool,
    width: usize,
    is_code_like: bool,
    is_shell: bool,
) -> Vec<Line<'static>> {
    let rows = content.lines().collect::<Vec<_>>();
    if rows.len() < 2 {
        return rows
            .into_iter()
            .map(|row| {
                Line::from(Span::styled(
                    row.to_owned(),
                    Style::default().fg(theme.text),
                ))
            })
            .collect();
    }
    let total_width = card_width(width);
    let inner = total_width.saturating_sub(4).max(1);
    let title = rows[0]
        .strip_prefix("┌─ ")
        .and_then(|rest| rest.find(" ─").map(|index| rest[..index].trim().to_owned()))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| message.label.clone());
    let summary = rows
        .get(1)
        .map(|row| strip_card_row(row))
        .unwrap_or_default();
    let body = rows[2..rows.len().saturating_sub(1)]
        .iter()
        .map(|row| strip_card_row(row))
        .collect::<Vec<_>>();
    let body_start = body.iter().position(|row| !row.is_empty()).unwrap_or(0);
    let body_end = body
        .iter()
        .rposition(|row| !row.is_empty())
        .map_or(body_start, |index| index + 1);
    let body = &body[body_start.min(body_end)..body_end];

    let line_limit = if is_shell { 200 } else { 400 };
    let total = body.len().min(line_limit);
    let expanded = expand_all || message.expanded;
    let visible = if expanded { total } else { total.min(5) };

    let language = message
        .tool_language
        .as_deref()
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| {
            message
                .tool_path
                .as_deref()
                .and_then(|path| std::path::Path::new(path).extension())
                .and_then(std::ffi::OsStr::to_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();

    let mut output = vec![card_top_line(&title, total_width, theme)];
    push_card_row(
        &mut output,
        vec![Span::styled(
            truncate_card_text(&summary, inner),
            Style::default()
                .fg(theme.muted)
                .add_modifier(Modifier::empty()),
        )],
        inner,
        theme,
    );
    push_card_row(&mut output, Vec::new(), inner, theme);

    for raw in body.iter().take(visible) {
        if let Some((prefix, code)) = parse_numbered_body(raw) {
            let prefix_width = display_width(&prefix);
            let available = inner.saturating_sub(prefix_width).max(8);
            for (index, chunk) in wrap_card_text(&code, available).iter().enumerate() {
                let mut segments = Vec::new();
                if index == 0 {
                    segments.push(Span::styled(
                        prefix.clone(),
                        Style::default().fg(theme.muted).bg(theme.panel),
                    ));
                } else {
                    segments.push(Span::raw(" ".repeat(prefix_width)));
                }
                if is_code_like && !is_plain_language(&language) {
                    segments.extend(highlight_code_line(chunk, &language, theme));
                } else {
                    segments.push(Span::styled(
                        chunk.clone(),
                        Style::default().fg(theme.text).bg(theme.panel),
                    ));
                }
                push_card_row(&mut output, segments, inner, theme);
            }
        } else if raw.starts_with('+') || raw.starts_with('-') || raw.starts_with("@@") {
            let marker_len = if raw.starts_with("@@") {
                2
            } else {
                raw.chars().next().map(char::len_utf8).unwrap_or(0)
            };
            let (marker, rest) = raw.split_at(marker_len);
            let color = diff_line_color(raw, theme);
            let available = inner.saturating_sub(2).max(8);
            for (index, chunk) in wrap_card_text(rest.trim_start(), available)
                .iter()
                .enumerate()
            {
                let mut segments = Vec::new();
                if index == 0 {
                    segments.push(Span::styled(
                        format!("{marker} "),
                        Style::default().fg(color).add_modifier(Modifier::BOLD),
                    ));
                } else {
                    segments.push(Span::raw("  "));
                }
                if is_code_like && !is_plain_language(&language) {
                    segments.extend(highlight_code_line(chunk, &language, theme));
                } else {
                    segments.push(Span::styled(chunk.clone(), Style::default().fg(theme.text)));
                }
                push_card_row(&mut output, segments, inner, theme);
            }
        } else {
            let body_color = if message.role == MessageRole::Error {
                theme.error
            } else {
                theme.text
            };
            for chunk in wrap_card_text(raw, inner) {
                push_card_row(
                    &mut output,
                    plain_body_spans(&chunk, theme, body_color),
                    inner,
                    theme,
                );
            }
        }
    }

    if visible < total {
        let text = format!(
            ".. +{} more lines (press Ctrl+O to expand)",
            total - visible
        );
        push_card_row(
            &mut output,
            vec![Span::styled(
                truncate_card_text(&text, inner),
                Style::default().fg(theme.muted),
            )],
            inner,
            theme,
        );
    } else if expanded && total > 0 {
        push_card_row(
            &mut output,
            vec![Span::styled(
                truncate_card_text(".. (press Ctrl+O to collapse)", inner),
                Style::default().fg(theme.muted),
            )],
            inner,
            theme,
        );
    }
    if body.len() > line_limit {
        push_card_row(
            &mut output,
            vec![Span::styled(
                truncate_card_text(&format!(".. output capped at {line_limit} lines"), inner),
                Style::default().fg(theme.muted),
            )],
            inner,
            theme,
        );
    }
    output.push(card_bottom_line(total_width, theme));
    output
}

fn strip_terminal_controls(text: &str) -> String {
    let chars = text.chars().collect::<Vec<_>>();
    let mut cleaned = String::with_capacity(text.len());
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if ch == '\x1b' {
            index += 1;
            match chars.get(index) {
                Some('[') => {
                    index += 1;
                    while index < chars.len() {
                        let final_byte = ('@'..='~').contains(&chars[index]);
                        index += 1;
                        if final_byte {
                            break;
                        }
                    }
                }
                Some(']') => {
                    index += 1;
                    while index < chars.len() {
                        if chars[index] == '\x07' {
                            index += 1;
                            break;
                        }
                        if chars[index] == '\x1b' && chars.get(index + 1) == Some(&'\\') {
                            index += 2;
                            break;
                        }
                        index += 1;
                    }
                }
                Some(_) => index += 1,
                None => break,
            }
            continue;
        }
        if ch == '\r' {
            index += 1;
            continue;
        }
        if ch == '\t' {
            cleaned.push(' ');
        } else if ch == '\n' {
            cleaned.push('\n');
        } else if !ch.is_control() && !('\u{2800}'..='\u{28ff}').contains(&ch) {
            cleaned.push(ch);
        }
        index += 1;
    }
    cleaned
}

fn markdown_lines(source: &str, theme: Theme, width: usize, ascii: bool) -> Vec<Line<'static>> {
    let mut output = Vec::new();
    let mut code_fence = None;
    let mut language = String::new();
    let mut code_line = 0usize;
    let source = source.replace('\r', "");
    let lines: Vec<_> = source.split('\n').collect();
    let mut pos = 0;
    while let Some(&raw) = lines.get(pos) {
        pos += 1;
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        if let Some(marker) = ["```", "~~~"]
            .into_iter()
            .find(|m| trimmed.starts_with(m) && code_fence.is_none_or(|current| current == *m))
        {
            if code_fence.is_none() {
                code_fence = Some(marker);
                let fence = &trimmed[marker.len()..];
                language = fence.trim().to_ascii_lowercase();
                code_line = 0;
                if !language.is_empty() {
                    output.push(Line::from(Span::styled(
                        format!(" {language}"),
                        Style::default().fg(theme.muted),
                    )));
                }
            } else {
                code_fence = None;
                language.clear();
            }
            continue;
        }
        if code_fence.is_some() {
            code_line += 1;
            let prefix = format!(" {code_line:>3} {} ", if ascii { "|" } else { "│" });
            let tint = if language == "diff" {
                if line.starts_with('+') {
                    theme.success
                } else if line.starts_with('-') {
                    theme.error
                } else {
                    theme.muted
                }
            } else {
                theme.text
            };
            let mut spans = vec![Span::styled(prefix, Style::default().fg(theme.muted))];
            if language == "diff" || is_plain_language(&language) {
                spans.push(Span::styled(
                    line.to_owned(),
                    Style::default().fg(tint).bg(theme.panel),
                ));
            } else {
                spans.extend(highlight_code_line(line, &language, theme));
            }
            output.push(Line::from(spans));
            continue;
        }
        if let Some((used, rows)) = table::render(&lines[pos - 1..], theme, width, ascii) {
            pos += used - 1;
            output.extend(rows);
            continue;
        }
        if trimmed.is_empty() {
            output.push(Line::from(""));
            continue;
        }
        let heading_prefix = trimmed.chars().take_while(|ch| *ch == '#').count();
        if (1..=6).contains(&heading_prefix) && trimmed[heading_prefix..].starts_with(' ') {
            let heading = trimmed[heading_prefix..]
                .trim()
                .trim_end_matches('#')
                .trim();
            let heading_style = Style::default()
                .fg(if heading_prefix <= 2 {
                    theme.accent
                } else {
                    theme.warning
                })
                .add_modifier(Modifier::BOLD);
            output.push(Line::from(inline_spans(heading, theme, heading_style)));
        } else if let Some((indent, text)) = split_bullet(line) {
            let prefix = format!("{}• ", "  ".repeat((indent / 2).min(3)));
            let mut spans = vec![Span::styled(prefix, Style::default().fg(theme.muted))];
            spans.extend(inline_spans(text, theme, Style::default().fg(theme.text)));
            output.push(Line::from(spans));
        } else if let Some((indent, number, text)) = split_ordered_indented(line) {
            let prefix = format!("{}{}. ", "  ".repeat((indent / 2).min(3)), number);
            let mut spans = vec![Span::styled(prefix, Style::default().fg(theme.muted))];
            spans.extend(inline_spans(text, theme, Style::default().fg(theme.text)));
            output.push(Line::from(spans));
        } else if trimmed.starts_with('>') {
            let mut spans = vec![Span::styled("│ ", Style::default().fg(theme.accent))];
            spans.extend(inline_spans(
                trimmed.trim_start_matches('>').trim(),
                theme,
                Style::default()
                    .fg(theme.muted)
                    .add_modifier(Modifier::ITALIC),
            ));
            output.push(Line::from(spans));
        } else {
            output.push(Line::from(inline_spans(
                line,
                theme,
                Style::default().fg(theme.text),
            )));
        }
    }
    output
}

fn split_bullet(line: &str) -> Option<(usize, &str)> {
    let indent = line.bytes().take_while(u8::is_ascii_whitespace).count();
    let content = &line[indent..];
    let rest = content
        .strip_prefix("- ")
        .or_else(|| content.strip_prefix("* "))
        .or_else(|| content.strip_prefix("+ "))?;
    Some((indent, rest))
}

fn split_ordered_indented(line: &str) -> Option<(usize, &str, &str)> {
    let indent = line.bytes().take_while(u8::is_ascii_whitespace).count();
    let (number, rest) = split_ordered(&line[indent..])?;
    if number.len() > 3 {
        return None;
    }
    Some((indent, number, rest))
}

fn is_plain_language(language: &str) -> bool {
    matches!(
        language,
        "" | "plain" | "plaintext" | "text" | "txt" | "log" | "csv"
    )
}

pub(super) fn highlight_code_line(line: &str, language: &str, theme: Theme) -> Vec<Span<'static>> {
    let language = language.to_ascii_lowercase();
    let javascript = matches!(
        language.as_str(),
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "javascript" | "typescript"
    );
    let rust = matches!(language.as_str(), "rs" | "rust");
    let python = matches!(language.as_str(), "py" | "pyw" | "python");
    let shell = matches!(language.as_str(), "sh" | "bash" | "zsh" | "shell");
    let markup = matches!(
        language.as_str(),
        "html" | "htm" | "xml" | "svg" | "jsx" | "tsx"
    );
    let css = matches!(language.as_str(), "css" | "scss" | "less");
    let json = matches!(language.as_str(), "json" | "jsonc" | "jsonl");
    let mut spans = Vec::new();
    let mut offset = 0usize;
    let mut in_tag = false;
    let mut tag_name_expected = false;

    while offset < line.len() {
        let tail = &line[offset..];
        let first = tail.chars().next().unwrap_or_default();
        let char_len = first.len_utf8();
        let comment_marker = if tail.starts_with("//")
            || ((python || shell || language == "yaml" || language == "toml")
                && tail.starts_with('#'))
            || (markup && tail.starts_with("<!--"))
        {
            Some(if tail.starts_with("<!--") { "-->" } else { "" })
        } else if tail.starts_with("/*") {
            Some("*/")
        } else {
            None
        };
        if let Some(end_marker) = comment_marker {
            let end = if end_marker.is_empty() {
                line.len()
            } else {
                tail.find(end_marker)
                    .map(|index| offset + index + end_marker.len())
                    .unwrap_or(line.len())
            };
            spans.push(Span::styled(
                line[offset..end].to_owned(),
                Style::default()
                    .fg(theme.muted)
                    .add_modifier(Modifier::ITALIC),
            ));
            offset = end;
            continue;
        }

        if matches!(first, '\'' | '"' | '`') {
            let mut end = offset + char_len;
            let mut escaped = false;
            for ch in line[end..].chars() {
                end += ch.len_utf8();
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == first {
                    break;
                }
            }
            let color = if json && line[end..].trim_start().starts_with(':') {
                theme.accent
            } else {
                theme.success
            };
            spans.push(Span::styled(
                line[offset..end].to_owned(),
                Style::default().fg(color).bg(theme.panel),
            ));
            offset = end;
            continue;
        }

        if first.is_ascii_digit() {
            let end = tail
                .char_indices()
                .take_while(|(_, ch)| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | 'x'))
                .map(|(index, ch)| index + ch.len_utf8())
                .last()
                .unwrap_or(char_len);
            spans.push(Span::styled(
                tail[..end].to_owned(),
                Style::default().fg(theme.warning).bg(theme.panel),
            ));
            offset += end;
            continue;
        }

        if first.is_alphabetic() || matches!(first, '_' | '$') {
            let end = tail
                .char_indices()
                .take_while(|(_, ch)| ch.is_alphanumeric() || matches!(ch, '_' | '$' | '-'))
                .map(|(index, ch)| index + ch.len_utf8())
                .last()
                .unwrap_or(char_len);
            let word = &tail[..end];
            let after = tail[end..].trim_start();
            let keyword = is_code_keyword(word, javascript, rust, python, shell);
            let color = if markup && in_tag {
                if tag_name_expected {
                    tag_name_expected = false;
                    theme.accent
                } else {
                    theme.warning
                }
            } else if css && after.starts_with(':') {
                theme.accent
            } else if matches!(
                word,
                "true" | "false" | "null" | "undefined" | "None" | "nil"
            ) {
                theme.warning
            } else if keyword {
                theme.accent
            } else if first.is_uppercase() {
                theme.success
            } else {
                theme.text
            };
            spans.push(Span::styled(
                word.to_owned(),
                Style::default().fg(color).bg(theme.panel).add_modifier(
                    if keyword || (markup && in_tag) {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    },
                ),
            ));
            offset += end;
            continue;
        }

        let color = if markup && first == '<' {
            in_tag = true;
            tag_name_expected = true;
            theme.muted
        } else if markup && first == '>' {
            in_tag = false;
            theme.muted
        } else if matches!(first, '(' | ')' | '{' | '}' | '[' | ']' | ';' | ',') {
            theme.muted
        } else if matches!(first, '=' | '+' | '-' | '*' | '/' | '!' | ':' | '|' | '&') {
            theme.warning
        } else {
            theme.text
        };
        spans.push(Span::styled(
            first.to_string(),
            Style::default().fg(color).bg(theme.panel),
        ));
        offset += char_len;
    }
    if spans.is_empty() {
        spans.push(Span::styled(
            String::new(),
            Style::default().fg(theme.text).bg(theme.panel),
        ));
    }
    spans
}

fn is_code_keyword(word: &str, javascript: bool, rust: bool, python: bool, shell: bool) -> bool {
    (javascript
        && matches!(
            word,
            "async"
                | "await"
                | "break"
                | "case"
                | "catch"
                | "class"
                | "const"
                | "continue"
                | "default"
                | "else"
                | "export"
                | "extends"
                | "for"
                | "from"
                | "function"
                | "if"
                | "import"
                | "in"
                | "interface"
                | "let"
                | "new"
                | "of"
                | "return"
                | "switch"
                | "throw"
                | "try"
                | "type"
                | "var"
                | "while"
                | "yield"
        ))
        || (rust
            && matches!(
                word,
                "as" | "async"
                    | "await"
                    | "const"
                    | "crate"
                    | "else"
                    | "enum"
                    | "fn"
                    | "for"
                    | "if"
                    | "impl"
                    | "let"
                    | "loop"
                    | "match"
                    | "mod"
                    | "move"
                    | "mut"
                    | "pub"
                    | "ref"
                    | "return"
                    | "self"
                    | "Self"
                    | "struct"
                    | "trait"
                    | "use"
                    | "where"
                    | "while"
            ))
        || (python
            && matches!(
                word,
                "and"
                    | "as"
                    | "assert"
                    | "async"
                    | "await"
                    | "class"
                    | "def"
                    | "elif"
                    | "else"
                    | "except"
                    | "False"
                    | "for"
                    | "from"
                    | "if"
                    | "import"
                    | "in"
                    | "is"
                    | "lambda"
                    | "None"
                    | "not"
                    | "or"
                    | "pass"
                    | "raise"
                    | "return"
                    | "True"
                    | "try"
                    | "while"
                    | "with"
                    | "yield"
            ))
        || (shell
            && matches!(
                word,
                "case"
                    | "do"
                    | "done"
                    | "elif"
                    | "else"
                    | "esac"
                    | "fi"
                    | "for"
                    | "function"
                    | "if"
                    | "in"
                    | "select"
                    | "then"
                    | "time"
                    | "until"
                    | "while"
            ))
}

pub(super) fn inline_spans(text: &str, theme: Theme, base: Style) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let has_explicit_emphasis = text.contains("**") || text.contains("<highlight");
    let fallback = if has_explicit_emphasis {
        None
    } else {
        fallback_emphasis_range(text)
    };
    let mut offset = 0usize;
    while offset < text.len() {
        let tail = &text[offset..];
        if let Some((start, end)) = fallback
            && start == offset
        {
            spans.push(Span::styled(
                text[start..end].to_owned(),
                base.fg(theme.highlight).add_modifier(Modifier::BOLD),
            ));
            offset = end;
            continue;
        }
        if tail.starts_with("**")
            && let Some(end) = tail[2..].find("**")
        {
            spans.push(Span::styled(
                tail[2..2 + end].to_owned(),
                base.fg(theme.highlight).add_modifier(Modifier::BOLD),
            ));
            offset += end + 4;
            continue;
        }
        if tail.starts_with('`')
            && let Some(end) = tail[1..].find('`')
        {
            spans.push(Span::styled(
                tail[1..1 + end].to_owned(),
                Style::default().fg(theme.warning).bg(theme.panel),
            ));
            offset += end + 2;
            continue;
        }
        if tail.starts_with("<highlight")
            && let (Some(open_end), Some(close)) = (tail.find('>'), tail.find("</highlight>"))
            && close >= open_end
        {
            let opening = &tail[..=open_end];
            let color = highlight_color(opening).unwrap_or(theme.accent);
            spans.push(Span::styled(
                tail[open_end + 1..close].to_owned(),
                base.fg(color).add_modifier(Modifier::BOLD),
            ));
            offset += close + "</highlight>".len();
            continue;
        }
        if tail.starts_with('[')
            && let Some(label_end) = tail.find("](")
            && let Some(url_end) = tail[label_end + 2..].find(')')
        {
            spans.push(Span::styled(
                tail[1..label_end].to_owned(),
                base.fg(theme.accent).add_modifier(Modifier::UNDERLINED),
            ));
            offset += label_end + url_end + 3;
            continue;
        }
        let mut next = next_inline_marker(
            text,
            offset + text[offset..].chars().next().unwrap().len_utf8(),
        );
        if let Some((start, _)) = fallback
            && start > offset
        {
            next = next.min(start);
        }
        spans.push(Span::styled(text[offset..next].to_owned(), base));
        offset = next;
    }
    if spans.is_empty() {
        spans.push(Span::styled(String::new(), base));
    }
    spans
}

fn fallback_emphasis_range(text: &str) -> Option<(usize, usize)> {
    let leading = text.len() - text.trim_start().len();
    let remaining = &text[leading..];
    if let Some(colon) = remaining.find(':')
        && colon > 0
        && colon <= 42
        && remaining[colon + 1..]
            .chars()
            .next()
            .is_none_or(char::is_whitespace)
    {
        return Some((leading, leading + colon + 1));
    }
    for (start, ch) in text.char_indices() {
        if !ch.is_ascii_digit() {
            continue;
        }
        let mut end = start;
        for (offset, next) in text[start..].char_indices() {
            if next.is_ascii_digit() || next == ',' || next == '.' {
                end = start + offset + next.len_utf8();
            } else if next == '%' {
                end = start + offset + next.len_utf8();
                break;
            } else {
                break;
            }
        }
        return Some((start, end));
    }
    None
}

fn next_inline_marker(text: &str, start: usize) -> usize {
    text[start..]
        .char_indices()
        .find(|(_, ch)| matches!(ch, '*' | '`' | '<' | '['))
        .map(|(index, _)| start + index)
        .unwrap_or(text.len())
}

fn highlight_color(opening: &str) -> Option<Color> {
    let (_, value) = opening.split_once("color")?;
    let (_, value) = value.split_once('=')?;
    let quote = value.trim_start().chars().next()?;
    if quote != '\'' && quote != '"' {
        return None;
    }
    let value = value.trim_start().get(1..)?.split(quote).next()?;
    let color = parse_color(value);
    (color != Color::Reset).then_some(color)
}

fn split_ordered(line: &str) -> Option<(&str, &str)> {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0
        || digits > 3
        || line
            .as_bytes()
            .get(digits)
            .is_none_or(|ch| *ch != b'.' && *ch != b')')
        || line.as_bytes().get(digits + 1) != Some(&b' ')
    {
        return None;
    }
    Some((&line[..digits], &line[digits + 2..]))
}

fn draw_picker(frame: &mut Frame<'_>, area: Rect, picker: &Picker, app: &App, theme: Theme) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    frame.render_widget(Clear, area);
    if super::plugin_view::draw(frame, area, picker, app, theme) {
        return;
    }
    match picker.kind {
        PickerKind::Status => return super::status::draw(frame, area, picker, app, theme),
        PickerKind::Effort => return super::effort::draw(frame, area, picker, &app.model, theme),
        PickerKind::Theme => return draw_theme_picker(frame, area, picker, app, theme),
        kind if kind.model_list() => {
            return super::model_picker::draw(frame, area, picker, app, theme);
        }
        _ => {}
    }
    frame.render_widget(surface(theme.panel), area);
    let mut inner = area.inner(ratatui::layout::Margin::new(1, 0));
    let title = compact_text(&picker.title, inner.width.into());
    frame.render_widget(
        Paragraph::new(title).style(
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        inner,
    );
    inner.y = inner.y.saturating_add(1);
    inner.height = inner.height.saturating_sub(1);
    if inner.height == 0 {
        return;
    }
    let inner = if let Some(q) = app
        .question
        .as_ref()
        .filter(|_| picker.kind == PickerKind::Question)
    {
        let mut prompt = q.question.clone();
        if !q.description.is_empty() {
            prompt.push_str("  ");
            prompt.push_str(&q.description);
        }
        let h = display_width(&prompt)
            .div_ceil(inner.width.max(1) as usize)
            .clamp(1, 5) as u16;
        let chunks = Layout::vertical([
            Constraint::Length(h.min(inner.height.saturating_sub(2))),
            Constraint::Min(1),
        ])
        .split(inner);
        frame.render_widget(
            Paragraph::new(prompt)
                .wrap(Wrap { trim: true })
                .style(Style::default().fg(theme.text)),
            chunks[0],
        );
        chunks[1]
    } else {
        inner
    };
    let header = if matches!(
        picker.kind,
        PickerKind::JobOutput | PickerKind::Inspect | PickerKind::Side
    ) {
        "↑↓ scroll · ←→ pan · Home/End · Esc close".into()
    } else if matches!(picker.kind, PickerKind::Agents | PickerKind::Tasks) {
        if area.width >= 52 {
            "← → tabs · ↑↓ move · Enter select · Esc return".into()
        } else {
            "← → tabs · Enter select".into()
        }
    } else if picker.kind == PickerKind::Thinking {
        "↑↓ move · Enter save · Esc back".into()
    } else if picker.kind == PickerKind::Access {
        match picker.selected {
            1 => "Inspect files · no edits or shell",
            2 => "Targeted edits · confirm sensitive tools",
            3 if area.width < 54 => "This run · no tool prompts",
            3 => "This run · shell, edits and MCP without prompts",
            _ => "Ask before changes and shell commands",
        }
        .into()
    } else if picker.kind == PickerKind::Commands {
        format!(
            "Search › {}   ·   {} matches",
            picker.query,
            picker.options.len()
        )
    } else if picker.kind == PickerKind::ModelSource {
        "Search models · type to filter installed".into()
    } else if picker.kind == PickerKind::Question {
        if !picker.query.is_empty() {
            let tail = picker
                .query
                .chars()
                .rev()
                .take(inner.width.saturating_sub(3) as usize)
                .collect::<Vec<_>>();
            format!("› {}▏", tail.iter().rev().collect::<String>())
        } else if app.question.as_ref().is_some_and(|q| q.confirmation) {
            "Enter confirm · Esc cancel".into()
        } else if picker.multi_select {
            "Space select · Enter confirm · Esc cancel".into()
        } else {
            "Type an answer or select · Enter confirm · Esc cancel".into()
        }
    } else {
        "↑↓ move · Enter select · Esc close".into()
    };
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Min(1)])
        .split(inner);
    frame.render_widget(
        Paragraph::new(header).style(Style::default().fg(theme.muted)),
        rows[0],
    );
    let start = picker
        .selected
        .saturating_sub(rows[1].height.saturating_sub(1) as usize);
    let options = picker
        .options
        .iter()
        .enumerate()
        .skip(start)
        .take(rows[1].height as usize)
        .map(|(index, option)| {
            let selected = index == picker.selected;
            let option = if matches!(
                picker.kind,
                PickerKind::JobOutput | PickerKind::Inspect | PickerKind::Side
            ) {
                option
                    .chars()
                    .skip(picker.query.parse::<usize>().unwrap_or(0))
                    .take(rows[1].width as usize * 3)
                    .collect()
            } else if picker.kind == PickerKind::Thinking {
                if option == "On" {
                    "On   · Show activity and verify".into()
                } else {
                    "Off  · Standard replies".into()
                }
            } else {
                picker.display(option)
            };
            let option =
                if app.question.as_ref().and_then(|q| q.recommended.as_ref()) == Some(&option) {
                    format!("{option} · recommended")
                } else {
                    option
                };
            let checked = picker.multi_select && app.multi_selected.contains(&index);
            let label = if checked {
                format!("› [✓] {option}")
            } else if selected {
                format!("› {option}")
            } else {
                format!("  {option}")
            };
            let style = if selected {
                Style::default()
                    .fg(theme.accent)
                    .bg(theme.user)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.text)
            };
            let mut label = compact_text(&label, rows[1].width.into());
            if selected {
                label.push_str(
                    &" ".repeat(usize::from(rows[1].width).saturating_sub(display_width(&label))),
                );
            }
            Line::from(Span::styled(label, style))
        })
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(Text::from(options)), rows[1]);
}

fn draw_theme_picker(frame: &mut Frame<'_>, area: Rect, picker: &Picker, app: &App, theme: Theme) {
    frame.render_widget(surface(theme.panel), area);
    let inner = area.inner(ratatui::layout::Margin::new(1, 0));
    if inner.is_empty() {
        return;
    }
    let preview = resolve(
        picker
            .options
            .get(picker.selected)
            .unwrap_or(&app.theme_name),
        &app.settings,
    );
    let bold = Style::default()
        .fg(theme.accent)
        .add_modifier(Modifier::BOLD);
    let scope = if app.theme_scope_session {
        "session"
    } else {
        "global"
    };
    let title = format!(
        "Theme   {}/{}   ·   {scope}",
        picker.selected + 1,
        picker.options.len()
    );
    // Always keep the active choice visible. On very short terminals give
    // the preview its first row before reserving space for menu chrome.
    let [title_area, body, help] = inner.layout(&Layout::vertical([
        Constraint::Length(u16::from(inner.height >= 3)),
        Constraint::Min(1),
        Constraint::Length(u16::from(inner.height >= 4)),
    ]));
    frame.render_widget(
        Paragraph::new(compact_text(&title, inner.width.into())).style(bold),
        title_area,
    );
    let preview_rows = match body.height {
        0 | 1 => 0,
        2..=4 => 1,
        h => (h - 3).min(5),
    };
    let [code, list] = body.layout(&Layout::vertical([
        Constraint::Length(preview_rows),
        Constraint::Min(1),
    ]));
    let visible = list.height as usize;
    let start = picker
        .selected
        .saturating_sub(visible / 2)
        .min(picker.options.len().saturating_sub(visible));
    let names = picker
        .options
        .iter()
        .enumerate()
        .skip(start)
        .take(visible)
        .map(|(i, key)| {
            let selected = i == picker.selected;
            let style = if selected {
                bold.bg(theme.user)
            } else {
                Style::default().fg(theme.text)
            };
            let name_width = usize::from(list.width.saturating_sub(4));
            let mut label = compact_text(theme_label(key), name_width);
            if selected {
                label.push_str(&" ".repeat(name_width.saturating_sub(display_width(&label))));
            }
            Line::from(vec![
                Span::raw(if selected { "› " } else { "  " }),
                Span::styled(
                    "● ",
                    Style::default().fg(resolve(key, &app.settings).accent),
                ),
                Span::raw(label),
            ])
            .style(style)
        })
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(names), list);
    // Use the same lexer and styles as fenced Markdown. Keep a real syntax
    // sample in view even when the terminal can fit only one preview row.
    let samples: &[&str] = if code.height < 4 {
        if code.width >= 20 {
            &["let ready = true;", "fn greet() {}", "// Rust"]
        } else {
            &["let n = 42;", "run();", "// Rust"]
        }
    } else if code.width >= 25 {
        &[
            "let ready = true;",
            "fn greet() {",
            r#"    println!("Hello!");"#,
            "}",
            "// Rust",
        ]
    } else {
        &["let n = 42;", "if n > 0 {", "  run();", "}", "// Rust"]
    };
    let rows = samples
        .iter()
        .map(|line| Line::from(highlight_code_line(line, "rust", preview)))
        .collect::<Vec<_>>();
    frame.render_widget(
        Paragraph::new(rows)
            .style(Style::default().fg(preview.text))
            .block(surface(preview.background).padding(Padding::new(1, 0, 0, 0))),
        code,
    );
    let hint = match inner.width {
        46.. => "↑↓ preview   Tab scope   Enter save   Esc back",
        33.. => "↑↓   Tab scope   Enter save   Esc",
        21.. => "↑↓  Tab   Enter   Esc",
        _ => "↑↓ Enter Esc",
    };
    frame.render_widget(
        Paragraph::new(compact_text(hint, inner.width.into()))
            .style(Style::default().fg(theme.muted)),
        help,
    );
}

fn draw_composer(
    frame: &mut Frame<'_>,
    area: Rect,
    app: &mut App,
    theme: Theme,
    lines: &[InputVisualLine],
    cursor_chars: usize,
    content_width: usize,
) {
    app.last_composer_area = area;
    if area.height == 0 || area.width == 0 {
        app.last_composer_lines.clear();
        app.last_composer_scroll = 0;
        return;
    }
    let background = theme.user;
    let pad_left: u16 = if area.width >= 6 { 1 } else { 0 };
    let pad_right: u16 = if area.width >= 6 { 1 } else { 0 };
    let pad_top: u16 = if area.height >= 3 { 1 } else { 0 };
    let pad_bottom: u16 = if area.height >= 3 { 1 } else { 0 };
    let (cursor_line, cursor_col) = input_cursor_position(lines, cursor_chars);
    let visible_rows = area.height.saturating_sub(pad_top + pad_bottom).max(1) as usize;
    let start = cursor_line.saturating_sub(visible_rows.saturating_sub(1));
    let hint = if lines.len() == 1
        && app.input.is_empty()
        && app.picker.is_none()
        && app.pending_permission.is_none()
        && !app.shell_focus
        && app.question.is_none()
        && area.width >= 22
    {
        Some(if app.is_loading {
            "Queue a message"
        } else if app.model.is_empty() {
            "/models to connect"
        } else if app.plan_mode {
            "Describe a plan"
        } else if area.width < 31 {
            "Ask ExoFlow"
        } else if area.width < 52 {
            "Ask ExoFlow  ·  #folder"
        } else {
            "Ask ExoFlow   ·   #folder   ·   / commands"
        })
    } else {
        None
    };
    let shown = lines
        .iter()
        .skip(start)
        .take(visible_rows)
        .enumerate()
        .map(|(index, line)| {
            let actual = start + index;
            let prompt = if actual == 0 { "› " } else { "  " };
            Line::from(vec![
                Span::styled(
                    prompt,
                    Style::default()
                        .fg(if app.shell_focus {
                            theme.accent
                        } else {
                            theme.text
                        })
                        .bg(background),
                ),
                if let Some(hint) = hint.filter(|_| line.text.is_empty()) {
                    Span::styled(
                        crate::ui::r#box::fit(hint, content_width),
                        Style::default().fg(theme.muted).bg(background),
                    )
                } else {
                    Span::styled(
                        line.text.clone(),
                        Style::default().fg(theme.text).bg(background),
                    )
                },
            ])
        })
        .collect::<Vec<_>>();
    let block = surface(background).padding(Padding::new(pad_left, pad_right, pad_top, pad_bottom));
    frame.render_widget(Paragraph::new(Text::from(shown)).block(block), area);

    if let Some((sel_start_chars, sel_end_chars)) = app.input_selection_char_range() {
        let buf = frame.buffer_mut();
        let text_x = area.x.saturating_add(pad_left).saturating_add(2);
        let text_max_x = area.right().saturating_sub(pad_right);
        for (idx, line) in lines.iter().skip(start).take(visible_rows).enumerate() {
            let line_len_chars = line.char_end.saturating_sub(line.char_start);
            let overlap_start = sel_start_chars.max(line.char_start);
            let overlap_end = sel_end_chars.min(line.char_end);
            if overlap_start < overlap_end
                || (sel_start_chars <= line.char_end
                    && sel_end_chars > line.char_end
                    && line_len_chars == 0)
            {
                let c_start = overlap_start.saturating_sub(line.char_start);
                let c_end = overlap_end.saturating_sub(line.char_start);
                let prefix_w = display_width(&line.text.chars().take(c_start).collect::<String>());
                let sel_w = if overlap_start < overlap_end {
                    display_width(
                        &line
                            .text
                            .chars()
                            .skip(c_start)
                            .take(c_end.saturating_sub(c_start))
                            .collect::<String>(),
                    )
                } else {
                    1
                };
                let y = area.y.saturating_add(pad_top).saturating_add(idx as u16);
                let x0 = text_x.saturating_add(prefix_w as u16);
                let x1 = x0.saturating_add(sel_w.max(1) as u16).min(text_max_x);
                if y < area.bottom().saturating_sub(pad_bottom) {
                    for x in x0..x1 {
                        if let Some(cell) = buf.cell_mut((x, y)) {
                            cell.set_style(cell.style().add_modifier(Modifier::REVERSED));
                        }
                    }
                }
            }
        }
    }

    let composer_has_cursor = app.pending_permission.is_none()
        && app
            .picker
            .as_ref()
            .is_none_or(|picker| picker.kind == PickerKind::Question);
    if composer_has_cursor {
        let x = area
            .x
            .saturating_add(pad_left)
            .saturating_add(2)
            .saturating_add(cursor_col.min(content_width) as u16)
            .min(area.right().saturating_sub(1));
        let y = area
            .y
            .saturating_add(pad_top)
            .saturating_add(cursor_line.saturating_sub(start) as u16)
            .min(area.bottom().saturating_sub(1));
        frame.set_cursor_position((x, y));
    }

    app.last_composer_lines = lines.to_vec();
    app.last_composer_scroll = start;
}

fn draw_status(frame: &mut Frame<'_>, area: Rect, app: &App, theme: Theme) {
    if area.is_empty() {
        return;
    }
    let width = usize::from(area.width).saturating_sub(1);
    let muted = Style::default().fg(theme.muted);
    let message = if app.native_selection {
        Some("Select text · Esc resumes".to_owned())
    } else if app.is_loading {
        None
    } else {
        app.plugin_health
            .progress()
            .or_else(|| Some(app.status.clone()))
    };
    if let Some(text) = message {
        frame.render_widget(
            Paragraph::new(format!(" {}", compact_text(&text, width)))
                .style(Style::default().fg(theme.highlight)),
            area,
        );
        return;
    }
    let ms = app
        .working_since
        .map_or(0, |t| t.elapsed().as_millis() as u64);
    let speed = app.settings["animationSpeed"]
        .as_u64()
        .unwrap_or(100)
        .clamp(25, 300);
    let motion = app.motion().then_some(ms * speed / 100);
    let label = if app.pending_permission.is_some() || app.pending_question_reply.is_some() {
        "Waiting for input"
    } else if !app.streaming.is_empty() {
        "Responding"
    } else if app.status.is_empty() {
        "Waiting for model"
    } else {
        app.status.trim_end_matches('…')
    };
    let time = format!("  {}.{:01}s", ms / 1000, (ms / 100) % 10);
    let mut line = Line::from(" ");
    line.spans.extend(
        crate::ui::animation::shimmer(
            &compact_text(label, width.saturating_sub(time.len() + 2)),
            motion,
            theme,
        )
        .spans,
    );
    line.push_span(Span::styled(time, muted));
    let mut rows = vec![line];
    if area.height >= 2 {
        let workers = app.metrics.workers();
        let tip = if let Some(message) = app.queued.front() {
            let preview = message
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(width)
                .collect::<String>();
            format!("{} queued · /queue · {}", app.queued.len(), preview)
        } else if let Some(plan) = app.next_plan_mode {
            if plan {
                "Plan mode next turn".into()
            } else {
                "Agent mode next turn".into()
            }
        } else if workers > 0 {
            format!("{workers} active · /subagent to inspect")
        } else if !app.tasks.is_empty() {
            app.tasks.progress()
        } else if app.plan_mode {
            "Plan mode · read-only tools".into()
        } else if app.streaming.is_empty() {
            "Type to queue a follow-up".into()
        } else {
            "/copy pauses the view for selection".into()
        };
        rows.push(Line::from(Span::styled(
            format!("   └ {}", compact_text(&tip, width.saturating_sub(4))),
            muted,
        )));
    }
    frame.render_widget(Paragraph::new(rows), area);
}

fn draw_footer(frame: &mut Frame<'_>, area: Rect, app: &App, theme: Theme) {
    if !area.is_empty() {
        frame.render_widget(
            Paragraph::new(footer_line(app, area.width as usize, theme))
                .style(Style::default().bg(theme.panel)),
            area,
        )
    }
}

fn footer_line(app: &App, w: usize, theme: Theme) -> Line<'static> {
    if app.activity.focus.is_some() && app.picker.is_none() && app.pending_permission.is_none() {
        let keys = if w >= 58 {
            " Tab / ↑↓ move   ←→ fold   Enter toggle   Esc back   End latest"
        } else {
            " ↑↓ move  Enter toggle  Esc back"
        };
        return Line::from(Span::styled(
            crate::ui::r#box::fit(keys, w),
            Style::default().fg(theme.accent),
        ));
    }
    let (mode, color) = if app.plan_mode {
        ("Plan", theme.warning)
    } else {
        ("Agent", theme.accent)
    };
    let label = if w < mode.len() + 2 {
        compact_text(mode, w)
    } else {
        format!(" {mode} ")
    };
    let mut row = Line::from(Span::styled(
        label,
        Style::default()
            .bg(color)
            .fg(crate::ui::theme::contrast_ink(color))
            .add_modifier(Modifier::BOLD),
    ));
    // Reserve both the model and its gutter before admitting optional
    // fields. Use rendered cell widths for custom names and wide glyphs.
    let model = app.active_model_label();
    let right = match app.effort_choice().filter(|_| w >= 68) {
        Some(choice) => format!("{model} · {choice}"),
        None => model.into(),
    };
    let model_space = w.saturating_sub(row.width() + 3).min(40);
    if model_space < 3 {
        return row;
    }
    let right = compact_text(&right, model_space);
    let left_limit = w.saturating_sub(right.width() + 3);
    let muted = Style::default().fg(theme.muted);
    let mut field = |label: &str, style: Style| {
        let separator = if row.spans.len() == 1 { "  " } else { " · " };
        if row.width() + separator.width() + label.width() <= left_limit {
            row.push_span(Span::styled(separator, muted));
            row.push_span(Span::styled(label.to_owned(), style));
        }
    };
    if app.full_access && !app.plan_mode {
        field("Full access", Style::default().fg(theme.warning));
    }
    if app.is_loading {
        field(
            if w < 48 { "Esc stop" } else { "Esc interrupt" },
            Style::default().fg(theme.highlight),
        );
    }
    // Keep the saved preference distinct from an active reasoning event.
    // On narrow screens a single optional field usually fits.
    let thinking = app.thinking == Some(true);
    let prefer_mode = w < 48 || app.usage.total == 0;
    if thinking && prefer_mode {
        field("Thinking on", Style::default().fg(theme.accent));
    }
    if !app.plan_mode && !app.full_access {
        field(app.access_mode().label(), Style::default().fg(theme.text));
    }
    if app.usage.total > 0 {
        field(
            &format!(
                "{}{} tokens",
                if app.usage.estimated { "~" } else { "" },
                compact_number(app.usage.total)
            ),
            Style::default().fg(theme.highlight),
        );
    }
    if thinking && !prefer_mode {
        field("Thinking on", Style::default().fg(theme.accent));
    }
    if !app.tasks.is_empty() {
        field(&app.tasks.progress(), muted);
    }
    if !app.is_loading && app.picker.is_none() {
        field("Shift+Tab mode", muted);
    }
    row.push_span(" ".repeat(w.saturating_sub(row.width() + right.width() + 1)));
    row.push_span(Span::styled(right, Style::default().fg(theme.text)));
    row
}

pub fn composer_content_width(area_width: u16) -> usize {
    let pad_left: usize = if area_width >= 6 { 1 } else { 0 };
    let pad_right: usize = if area_width >= 6 { 1 } else { 0 };
    (area_width as usize)
        .saturating_sub(pad_left + pad_right + 2)
        .max(1)
}

pub fn wrap_input_lines(input: &str, max_width: usize) -> Vec<InputVisualLine> {
    let mut rows = Vec::new();
    let max_width = max_width.max(1);
    let mut char_offset = 0usize;
    let raw_lines: Vec<&str> = input.split('\n').collect();
    let line_count = raw_lines.len();
    for (raw_idx, raw) in raw_lines.into_iter().enumerate() {
        let raw_chars = raw.chars().count();
        if raw.is_empty() {
            rows.push(InputVisualLine {
                text: String::new(),
                char_start: char_offset,
                char_end: char_offset,
                is_hard_start: true,
            });
        } else {
            let mut current = String::new();
            let mut current_width = 0usize;
            let mut row_char_start = char_offset;
            let mut row_chars = 0usize;
            let mut is_hard_start = true;
            for character in raw.chars() {
                let char_width = character.width().unwrap_or(0);
                if current_width + char_width > max_width && !current.is_empty() {
                    rows.push(InputVisualLine {
                        text: std::mem::take(&mut current),
                        char_start: row_char_start,
                        char_end: row_char_start + row_chars,
                        is_hard_start,
                    });
                    row_char_start += row_chars;
                    row_chars = 0;
                    current_width = 0;
                    is_hard_start = false;
                }
                current.push(character);
                current_width += char_width;
                row_chars += 1;
            }
            rows.push(InputVisualLine {
                text: current,
                char_start: row_char_start,
                char_end: row_char_start + row_chars,
                is_hard_start,
            });
        }
        char_offset += raw_chars;
        if raw_idx + 1 < line_count {
            char_offset += 1; // '\n'
        }
    }
    if rows.is_empty() {
        rows.push(InputVisualLine {
            text: String::new(),
            char_start: 0,
            char_end: 0,
            is_hard_start: true,
        });
    }
    rows
}

pub fn input_cursor_position(lines: &[InputVisualLine], cursor_chars: usize) -> (usize, usize) {
    for (index, line) in lines.iter().enumerate() {
        if cursor_chars < line.char_end {
            let col = display_width(
                &line
                    .text
                    .chars()
                    .take(cursor_chars.saturating_sub(line.char_start))
                    .collect::<String>(),
            );
            return (index, col);
        }
        if cursor_chars == line.char_end {
            let next_is_soft_continuation = lines
                .get(index + 1)
                .is_some_and(|next| !next.is_hard_start && next.char_start == line.char_end);
            if next_is_soft_continuation {
                continue;
            }
            let col = display_width(&line.text);
            return (index, col);
        }
    }
    let last = lines.len().saturating_sub(1);
    (
        last,
        display_width(lines.get(last).map(|l| l.text.as_str()).unwrap_or("")),
    )
}

struct WrappedPlain {
    text: String,
    width: usize,
    hard_break_before: bool,
    soft_space_before: bool,
}

fn wrap_plain_line(raw: &str, max_width: usize) -> Vec<WrappedPlain> {
    let max_width = max_width.max(1);
    if raw.is_empty() {
        return vec![WrappedPlain {
            text: String::new(),
            width: 0,
            hard_break_before: true,
            soft_space_before: false,
        }];
    }
    let styled = wrap_styled_line(&Line::from(raw.to_owned()), max_width);
    styled
        .into_iter()
        .map(|w| WrappedPlain {
            text: w.plain,
            width: w.width,
            hard_break_before: w.hard_break_before,
            soft_space_before: w.soft_space_before,
        })
        .collect()
}

struct WrappedStyled {
    line: Line<'static>,
    plain: String,
    width: usize,
    hard_break_before: bool,
    soft_space_before: bool,
}

#[derive(Clone)]
struct StyleSeg {
    text: String,
    style: Style,
    width: usize,
}

fn wrap_styled_line(line: &Line<'static>, max_width: usize) -> Vec<WrappedStyled> {
    let max_width = max_width.max(1);
    let width = line.width();
    if width <= max_width {
        return vec![WrappedStyled {
            line: line.clone(),
            plain: line.to_string(),
            width,
            hard_break_before: true,
            soft_space_before: false,
        }];
    }

    // Tokenize spans into runs while merging contiguous non-whitespace across style boundaries
    // so inline styling (like foo**bar**) never splits mid-word unnecessarily.
    enum Unit {
        Space(StyleSeg),
        Word(Vec<StyleSeg>, usize),
    }

    let mut units: Vec<Unit> = Vec::new();
    let mut current_word: Vec<StyleSeg> = Vec::new();
    let mut current_word_w = 0usize;

    let flush_word = |units: &mut Vec<Unit>, word: &mut Vec<StyleSeg>, word_w: &mut usize| {
        if !word.is_empty() {
            units.push(Unit::Word(std::mem::take(word), *word_w));
            *word_w = 0;
        }
    };

    for span in &line.spans {
        let s = span.content.as_ref();
        if s.is_empty() {
            continue;
        }
        let mut idx = 0;
        while idx < s.len() {
            let tail = &s[idx..];
            let first = tail.chars().next().unwrap();
            let is_space = first == ' ';
            let run_len = tail
                .char_indices()
                .find(|(_, c)| (*c == ' ') != is_space)
                .map_or(tail.len(), |(off, _)| off);
            let piece = &tail[..run_len];
            let piece_w = display_width(piece);
            if is_space {
                flush_word(&mut units, &mut current_word, &mut current_word_w);
                units.push(Unit::Space(StyleSeg {
                    text: piece.to_owned(),
                    style: span.style,
                    width: piece_w,
                }));
            } else {
                current_word.push(StyleSeg {
                    text: piece.to_owned(),
                    style: span.style,
                    width: piece_w,
                });
                current_word_w += piece_w;
            }
            idx += run_len;
        }
    }
    flush_word(&mut units, &mut current_word, &mut current_word_w);

    if units.is_empty() {
        return vec![WrappedStyled {
            line: Line::from(""),
            plain: String::new(),
            width: 0,
            hard_break_before: true,
            soft_space_before: false,
        }];
    }

    let mut out: Vec<WrappedStyled> = Vec::new();
    let mut row_segs: Vec<StyleSeg> = Vec::new();
    let mut row_w = 0usize;
    let mut pending_space: Option<StyleSeg> = None;
    let mut next_hard = true;
    let mut next_soft_space = false;

    let push_seg = |segs: &mut Vec<StyleSeg>, seg: StyleSeg| {
        if let Some(last) = segs.last_mut()
            && last.style == seg.style
        {
            last.text.push_str(&seg.text);
            last.width += seg.width;
            return;
        }
        segs.push(seg);
    };

    let flush_row = |out: &mut Vec<WrappedStyled>,
                     segs: &mut Vec<StyleSeg>,
                     w: &mut usize,
                     hard: &mut bool,
                     soft_sp: &mut bool| {
        let mut plain = String::new();
        let mut spans = Vec::with_capacity(segs.len());
        for seg in segs.drain(..) {
            plain.push_str(&seg.text);
            spans.push(Span::styled(seg.text, seg.style));
        }
        out.push(WrappedStyled {
            line: Line::from(spans),
            plain,
            width: *w,
            hard_break_before: *hard,
            soft_space_before: *soft_sp,
        });
        *w = 0;
        *hard = false;
        *soft_sp = false;
    };

    for unit in units {
        match unit {
            Unit::Space(sp) => {
                if row_w == 0 && pending_space.is_none() && !next_hard {
                    // Preserve explicit spaces when they are leading indentation or multi-space runs.
                    if sp.text == " " {
                        next_soft_space = true;
                    } else {
                        push_seg(&mut row_segs, sp);
                        row_w = row_segs.iter().map(|s| s.width).sum();
                    }
                } else if row_w == 0 {
                    // Leading indentation on a hard line: emit up to max_width
                    for ch in sp.text.chars() {
                        let cw = ch.width().unwrap_or(0);
                        if row_w + cw > max_width && row_w > 0 {
                            flush_row(
                                &mut out,
                                &mut row_segs,
                                &mut row_w,
                                &mut next_hard,
                                &mut next_soft_space,
                            );
                        }
                        push_seg(
                            &mut row_segs,
                            StyleSeg {
                                text: ch.to_string(),
                                style: sp.style,
                                width: cw,
                            },
                        );
                        row_w += cw;
                    }
                } else if let Some(prev) = pending_space.as_mut() {
                    prev.text.push_str(&sp.text);
                    prev.width += sp.width;
                } else {
                    pending_space = Some(sp);
                }
            }
            Unit::Word(segs, word_w) => {
                let pend_w = pending_space.as_ref().map_or(0, |s| s.width);
                if row_w > 0 && row_w + pend_w + word_w > max_width {
                    let had_space = pending_space.take().is_some();
                    flush_row(
                        &mut out,
                        &mut row_segs,
                        &mut row_w,
                        &mut next_hard,
                        &mut next_soft_space,
                    );
                    if had_space {
                        next_soft_space = true;
                    }
                } else if let Some(sp) = pending_space.take()
                    && row_w + sp.width <= max_width
                {
                    push_seg(&mut row_segs, sp.clone());
                    row_w += sp.width;
                }

                if row_w + word_w <= max_width {
                    for seg in segs {
                        push_seg(&mut row_segs, seg);
                    }
                    row_w += word_w;
                } else {
                    // Keep combining marks and emoji sequences together across wraps.
                    use unicode_segmentation::UnicodeSegmentation;
                    for seg in segs {
                        for ch in seg.text.graphemes(true) {
                            let cw = ch.width();
                            if row_w > 0 && row_w + cw > max_width {
                                flush_row(
                                    &mut out,
                                    &mut row_segs,
                                    &mut row_w,
                                    &mut next_hard,
                                    &mut next_soft_space,
                                );
                            }
                            push_seg(
                                &mut row_segs,
                                StyleSeg {
                                    text: ch.to_string(),
                                    style: seg.style,
                                    width: cw,
                                },
                            );
                            row_w += cw;
                        }
                    }
                }
            }
        }
    }

    if let Some(sp) = pending_space.take()
        && row_w + sp.width <= max_width
    {
        push_seg(&mut row_segs, sp.clone());
        row_w += sp.width;
    }
    if !row_segs.is_empty() || out.is_empty() {
        flush_row(
            &mut out,
            &mut row_segs,
            &mut row_w,
            &mut next_hard,
            &mut next_soft_space,
        );
    }
    out
}

pub fn resolve_transcript_selection(
    rows: &[TranscriptRow],
    sel: TranscriptSelection,
) -> Option<((usize, usize), (usize, usize))> {
    let a = resolve_transcript_point(rows, sel.anchor)?;
    let b = resolve_transcript_point(rows, sel.focus)?;
    if a == b {
        return None;
    }
    Some(if a <= b { (a, b) } else { (b, a) })
}

fn resolve_transcript_point(rows: &[TranscriptRow], pt: TranscriptPoint) -> Option<(usize, usize)> {
    let mut last_for_entry: Option<(usize, &TranscriptRow)> = None;
    for (idx, row) in rows.iter().enumerate() {
        if row.entry_id == Some(pt.entry_id) {
            if row.entry_row == pt.entry_row {
                return Some((idx, pt.col.min(row.plain_width)));
            }
            last_for_entry = Some((idx, row));
        }
    }
    last_for_entry.map(|(idx, row)| (idx, pt.col.min(row.plain_width)))
}

pub fn extract_selected_transcript_text(
    rows: &[TranscriptRow],
    sel: TranscriptSelection,
) -> Option<String> {
    let ((start_row, start_col), (end_row, end_col)) = resolve_transcript_selection(rows, sel)?;
    let mut out = String::new();
    let mut wrote_any = false;
    for (r, row) in rows.iter().enumerate().take(end_row + 1).skip(start_row) {
        if row.is_padding {
            continue;
        }
        if wrote_any {
            if row.hard_break_before {
                out.push('\n');
            } else if row.soft_space_before {
                out.push(' ');
            }
        }
        let c_start = if r == start_row { start_col } else { 0 };
        let c_end = if r == end_row {
            end_col
        } else {
            row.plain_width
        };
        if c_start < c_end {
            out.push_str(&slice_by_display_cols(&row.plain_text, c_start, c_end));
        }
        wrote_any = true;
    }
    (!out.is_empty()).then_some(out)
}

pub fn slice_by_display_cols(text: &str, start_col: usize, end_col: usize) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    if start_col >= end_col {
        return String::new();
    }
    let mut result = String::new();
    let mut col = 0;
    for cluster in text.graphemes(true) {
        let end = col + cluster.width();
        if end > start_col && col < end_col {
            result.push_str(cluster);
        }
        col = end;
        if col >= end_col {
            break;
        }
    }
    result
}

pub fn display_col_to_char_offset(text: &str, target_col: usize) -> usize {
    let mut col = 0usize;
    for (idx, ch) in text.chars().enumerate() {
        let w = ch.width().unwrap_or(0);
        if col + w > target_col {
            return idx;
        }
        col += w;
    }
    text.chars().count()
}

pub fn word_bounds_at_col(text: &str, col: usize) -> (usize, usize) {
    let mut chars = Vec::new();
    let mut cur = 0usize;
    let mut hit = None;
    for ch in text.chars() {
        let w = ch.width().unwrap_or(0);
        let end = cur + w;
        if hit.is_none() && col < end {
            hit = Some(chars.len());
        }
        chars.push((ch, cur, end));
        cur = end;
    }
    if chars.is_empty() {
        return (0, 0);
    }
    let idx = hit.unwrap_or(chars.len().saturating_sub(1));
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let target_word = is_word(chars[idx].0);
    let target_ws = chars[idx].0.is_whitespace();
    let matches_class = |c: char| {
        if target_word {
            is_word(c)
        } else if target_ws {
            c.is_whitespace()
        } else {
            !is_word(c) && !c.is_whitespace()
        }
    };
    let mut start = idx;
    while start > 0 && matches_class(chars[start - 1].0) {
        start -= 1;
    }
    let mut end = idx;
    while end + 1 < chars.len() && matches_class(chars[end + 1].0) {
        end += 1;
    }
    (chars[start].1, chars[end].2)
}

pub fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

#[cfg(test)]
fn color_hex(color: Color) -> String {
    match color {
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        Color::Black => "#000000".into(),
        Color::White => "#ffffff".into(),
        _ => "#58a6ff".into(),
    }
}

fn display_path(path: &std::path::Path) -> String {
    let value = path.to_string_lossy().into_owned();
    std::env::var("HOME")
        .ok()
        .filter(|home| value.starts_with(home))
        .map_or(value.clone(), |home| value.replacen(&home, "~", 1))
}

pub(super) fn display_model(model: &str) -> &str {
    match model {
        "" => "Choose /models",
        "chatgpt-free" => "ChatGPT - Free",
        "deepseek-free" => "DeepSeek - Free",
        "custom/exollmai-fusion" => "Fusion — Auto",
        _ => model,
    }
}

fn compact_text(text: &str, max: usize) -> String {
    crate::ui::r#box::fit(text, max)
}

fn compact_number(value: u64) -> String {
    if value < 1000 {
        value.to_string()
    } else if value < 1_000_000 {
        format!("{:.1}k", value as f64 / 1000.0)
    } else {
        format!("{:.1}m", value as f64 / 1_000_000.0)
    }
}

fn theme_label(value: &str) -> &str {
    match value {
        "exocore" => "Exocore",
        "github-dark" => "GitHub Dark",
        "atom-one-dark" => "Atom One Dark",
        "catppuccin-mocha" => "Catppuccin Mocha",
        "shades-of-purple-dark" => "Shades Of Purple Dark",
        "tokyo-night-dark" => "Tokyo Night Dark",
        _ => value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_theme() -> Theme {
        Theme {
            accent: Color::Rgb(80, 160, 240),
            success: Color::Rgb(80, 200, 120),
            warning: Color::Rgb(240, 200, 80),
            error: Color::Rgb(240, 80, 80),
            text: Color::White,
            muted: Color::Gray,
            panel: Color::Black,
            highlight: Color::Rgb(255, 159, 67),
            ..resolve("exocore", &serde_json::Value::Null)
        }
    }

    #[test]
    fn theme_preview_stays_above_the_active_choice() {
        use ratatui::{Terminal, backend::TestBackend};
        let mut app = App::new("Alex".into(), None, None, false, false);
        app.open_theme_picker();
        app.picker.as_mut().unwrap().selected = 4;
        let picker = app.picker.as_ref().unwrap();
        for (width, height) in [(90, 15), (53, 15), (38, 9), (28, 4), (26, 2)] {
            let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
            let frame = term
                .draw(|frame| draw_theme_picker(frame, frame.area(), picker, &app, test_theme()))
                .unwrap();
            let lines = frame
                .buffer
                .content
                .chunks(width.into())
                .map(|line| line.iter().map(|cell| cell.symbol()).collect::<String>())
                .collect::<Vec<_>>();
            let code = lines
                .iter()
                .position(|line| line.contains("let ready"))
                .unwrap();
            let start = lines.iter().position(|line| line.contains('●')).unwrap();
            assert!(code < start, "{lines:?}");
            assert!(lines.iter().any(|line| line.contains("› ● default-dark")));
        }
    }

    #[test]
    fn session_summary_preserves_copyable_resume_and_measured_results() {
        let mut app = App::new("Alex".into(), None, None, false, false);
        app.session_id = "1700000000000000-123456".into();
        let saved = session_summary(&app, 53, 279, Depth::Mono);
        assert!(saved.contains("session saved · 4m 39s"));
        assert_eq!(saved.lines().count(), 2);
        assert!(!saved.contains("tool") && !saved.contains('\x1b'));
        app.tools_succeeded = 9;
        app.tools_failed = 1;
        for width in 1..=100 {
            let summary = session_summary(&app, width, 3661, Depth::Mono);
            assert!(summary.lines().all(|line| display_width(line) <= width));
            if width >= 20 {
                assert!(summary.contains("1h 01m 01s") && summary.contains("10 tools · 1 failed"));
                let (_, args) = summary.rsplit_once("exoflow ").unwrap();
                let cli =
                    crate::cli::parse_args(args.split_whitespace().map(str::to_owned)).unwrap();
                if width >= 34 {
                    assert_eq!(cli.session_id.as_ref(), Some(&app.session_id));
                } else {
                    assert!(cli.choose_session);
                }
            }
        }
        app.session_save_failed = true;
        let failed = session_summary(&app, 53, 10, Depth::Mono);
        assert!(failed.contains("save failed"));
        assert!(!failed.contains("saved") && !failed.contains("exoflow"));
    }

    fn card_fixture() -> String {
        let mut lines = vec![
            "┌─ Search ───────────────────────── (Ctrl+O) ─┐".to_owned(),
            "│ [search] query: test                         │".to_owned(),
            "│                                              │".to_owned(),
        ];
        for index in 1..=6 {
            lines.push(format!(
                "│ [{index}] Item {index}{}│",
                " ".repeat(48 - format!("[{index}] Item {index}").len())
            ));
        }
        lines.push("└──────────────────────────────────────────────┘".to_owned());
        lines.join("\n")
    }

    #[test]
    fn boxed_tool_panels_collapse_and_expand_with_unicode_borders() {
        let message = DisplayMessage {
            id: 1,
            revision: 0,
            role: MessageRole::Tool,
            label: "search".into(),
            text: card_fixture(),
            expanded: false,
            tool_command: None,
            tool_path: None,
            tool_language: None,
            phase: None,
        };
        let collapsed = boxed_tool_panel_lines(
            &message.text,
            &message,
            test_theme(),
            false,
            60,
            false,
            false,
        )
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
        assert!(collapsed.starts_with('┌'));
        assert!(collapsed.contains("└"));
        assert!(collapsed.contains("+1 more lines (press Ctrl+O to expand)"));
        assert!(!collapsed.contains("+---"));

        let mut expanded_message = message;
        expanded_message.expanded = true;
        let expanded = boxed_tool_panel_lines(
            &expanded_message.text,
            &expanded_message,
            test_theme(),
            false,
            60,
            false,
            false,
        )
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n");
        assert!(expanded.contains("(press Ctrl+O to collapse)"));
        assert!(expanded.contains("[6] Item 6"));
    }

    #[test]
    fn boxed_cards_never_wrap_when_rendered_at_their_width() {
        let text = synthesize_card(
            "Read: src/main.rs",
            "[read] file: src/main.rs | lines 1-1 of 1",
            "    1 │ fn main() {}",
            60,
        );
        let message = DisplayMessage {
            id: 1,
            revision: 0,
            role: MessageRole::Tool,
            label: "read".into(),
            text,
            expanded: false,
            tool_command: None,
            tool_path: Some("src/main.rs".into()),
            tool_language: None,
            phase: None,
        };
        let raw = message_lines(&message, test_theme(), false, 60);
        for line in &raw {
            println!(
                "RAW {:>3} {:?}",
                display_width(&line.to_string()),
                line.to_string()
            );
        }
        let rows = build_message_rows(&message, test_theme(), false, 60);
        for row in &rows {
            println!("DBG {:>3} {}", row.plain_width, row.plain_text);
        }
        assert_eq!(rows.len(), message.text.lines().count());
        assert!(rows.iter().all(|row| row.plain_width <= 60));
        assert!(
            rows.first()
                .is_some_and(|row| row.plain_text.starts_with('┌'))
        );
        assert!(
            rows.last()
                .is_some_and(|row| row.plain_text.starts_with('└'))
        );
    }

    #[test]
    fn diff_additions_and_deletions_follow_the_theme_success_and_error_colors() {
        let theme = test_theme();
        assert_eq!(diff_line_color("+added", theme), theme.success);
        assert_eq!(diff_line_color("-removed", theme), theme.error);
    }

    #[test]
    fn markdown_headings_do_not_leak_hash_markers() {
        let lines = markdown_lines(
            "### Top stories\n#### Sourcing caveat",
            test_theme(),
            80,
            false,
        );
        assert_eq!(
            lines.iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["Top stories", "Sourcing caveat"]
        );
    }

    #[test]
    fn explicit_highlights_keep_their_color_and_bold_uses_fallback_emphasis() {
        let lines = markdown_lines(
            "- <highlight color=\"#48c78e\">COP30</highlight> and **2 people**",
            test_theme(),
            80,
            false,
        );
        let spans = &lines[0].spans;
        let explicit = spans.iter().find(|span| span.content == "COP30").unwrap();
        let bold = spans
            .iter()
            .find(|span| span.content == "2 people")
            .unwrap();
        assert_eq!(explicit.style.fg, Some(Color::Rgb(72, 199, 142)));
        assert_eq!(bold.style.fg, Some(Color::Rgb(255, 159, 67)));
        assert!(bold.style.add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn fenced_code_keeps_its_language_and_source_for_highlighting() {
        let lines = markdown_lines(
            "```typescript\nconst answer = 42\n```",
            test_theme(),
            80,
            false,
        );
        assert_eq!(lines[0].to_string(), " typescript");
        assert!(lines[1].to_string().contains("const answer = 42"));
        assert!(lines[1].to_string().starts_with("   1 │ "));
    }

    #[test]
    fn user_bubble_fits_short_long_and_multiline_messages_uniformly() {
        let theme = test_theme();
        let short = DisplayMessage {
            id: 1,
            revision: 0,
            role: MessageRole::User,
            label: "Ada".into(),
            text: "hi".into(),
            expanded: false,
            tool_command: None,
            tool_path: None,
            tool_language: None,
            phase: None,
        };
        let short_rows = build_message_rows(&short, theme, false, 40);
        assert_eq!(short_rows.len(), 3); // top pad + "hi" + bottom pad
        assert!(short_rows[0].is_padding);
        assert!(!short_rows[1].is_padding);
        assert!(short_rows[2].is_padding);
        assert_eq!(short_rows[1].plain_text, "hi");
        // All rows span the full chat width (40 cols) with theme.user, matching the input bar.
        for row in &short_rows {
            assert_eq!(display_width(&row.line.to_string()), 40);
            for span in &row.line.spans {
                assert_eq!(span.style.bg, Some(theme.user));
            }
        }
        // Selection extraction on short full-width box copies only "hi" (no trailing filler).
        let short_extracted = extract_selected_transcript_text(
            &short_rows,
            TranscriptSelection {
                anchor: TranscriptPoint {
                    entry_id: 1,
                    entry_row: 1,
                    col: 0,
                },
                focus: TranscriptPoint {
                    entry_id: 1,
                    entry_row: 1,
                    col: 40,
                },
            },
        )
        .unwrap();
        assert_eq!(short_extracted, "hi");

        // Multiline with empty line inside
        let multi = DisplayMessage {
            id: 2,
            revision: 0,
            role: MessageRole::User,
            label: "Ada".into(),
            text: "alpha\n\nbeta longer line".into(),
            expanded: false,
            tool_command: None,
            tool_path: None,
            tool_language: None,
            phase: None,
        };
        let multi_rows = build_message_rows(&multi, theme, false, 40);
        assert_eq!(multi_rows.len(), 5); // top + 3 content + bottom
        for row in &multi_rows {
            assert_eq!(display_width(&row.line.to_string()), 40);
        }
        assert_eq!(multi_rows[1].plain_text, "alpha");
        assert_eq!(multi_rows[2].plain_text, "");
        assert_eq!(multi_rows[3].plain_text, "beta longer line");

        // Long paragraph + unbroken token at narrow width 20
        let long = DisplayMessage {
            id: 3,
            revision: 0,
            role: MessageRole::User,
            label: "Ada".into(),
            text: "This is a long paragraph with https://example.com/very/long/unbroken/path inside it.".into(),
            expanded: false,
            tool_command: None,
            tool_path: None,
            tool_language: None, phase: None,
        };
        let long_rows = build_message_rows(&long, theme, false, 20);
        assert!(long_rows.len() > 5);
        for row in &long_rows {
            assert!(display_width(&row.line.to_string()) <= 20);
            assert_eq!(
                display_width(&row.line.to_string()),
                display_width(&long_rows[0].line.to_string())
            );
        }
        let extracted = extract_selected_transcript_text(
            &long_rows,
            TranscriptSelection {
                anchor: TranscriptPoint {
                    entry_id: 3,
                    entry_row: 1,
                    col: 0,
                },
                focus: TranscriptPoint {
                    entry_id: 3,
                    entry_row: long_rows.len() - 2,
                    col: long_rows[long_rows.len() - 2].plain_width,
                },
            },
        )
        .unwrap();
        assert_eq!(extracted, long.text);
    }

    #[test]
    fn composer_cursor_stays_aligned_on_wrapped_and_multiline_input() {
        use ratatui::{Terminal, backend::TestBackend};

        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        // 16 chars wide -> content_width = 12
        let text = "abcdefghijklm\nnop";
        app.input = text.into();
        // Put cursor at 'o' (after "nop" -> byte 15, char 15 -> line 2, col 1: after 'n')
        app.cursor = text.len() - 2; // before 'o'

        let backend = TestBackend::new(16, 14);
        let mut terminal = Terminal::new(backend).unwrap();
        let frame_res = terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        // Composer should be at bottom above the one-row idle footer.
        // Wrapped lines: "abcdefghijkl" (row 0), "m" (row 1), "nop" (row 2) -> height = 3 + 2 = 5
        assert_eq!(app.last_composer_area.height, 5);
        assert_eq!(app.last_composer_area.y, 14 - 1 - 5);
        // Verify rendered cell at (3, area.y + 3) is 'n' and (4, area.y + 3) is 'o'
        assert_eq!(
            frame_res.buffer[(3, app.last_composer_area.y + 3)].symbol(),
            "n"
        );
        assert_eq!(
            frame_res.buffer[(4, app.last_composer_area.y + 3)].symbol(),
            "o"
        );
        // Cursor is at row 2 (y = area.y + 1 + 2 = 10), col 1 (x = area.x + 1 + 2 + 1 = 4)
        let pos = terminal.get_cursor_position().unwrap();
        assert_eq!((pos.x, pos.y), (4, app.last_composer_area.y + 1 + 2));
    }

    #[test]
    fn fox_bounds_stay_completely_static() {
        let app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        let area = Rect::new(0, 0, 100, 30);
        let b1 = fox_bounds(area, &app);
        std::thread::sleep(std::time::Duration::from_millis(260));
        let b2 = fox_bounds(area, &app);
        assert_eq!(b1, b2);
        assert!(b1.width > 0 && b1.height > 0);
    }

    #[test]
    fn home_fox_never_clips_across_terminal_sizes() {
        use ratatui::{Terminal, backend::TestBackend};
        for (w, h) in [(190, 48), (95, 28), (52, 24), (38, 18), (33, 14)] {
            let mut app = App::new("Ada".into(), None, None, false, false);
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            let frame = terminal.draw(|f| draw(f, &mut app)).unwrap();
            let layout = home_fox_layout(app.last_home_area, &app.settings).unwrap();
            let fox = layout.fox_rect;
            assert!(fox.height > 0 && fox.height <= 8 && fox.width == fox.height * 2);
            assert!(fox.bottom() <= layout.usable.bottom() && fox.right() < layout.info.x);
            assert!(layout.usable.width <= 86 && layout.usable.height <= 8);
            assert!(
                (fox.x..fox.right()).any(|x| frame.buffer[(x, fox.bottom() - 1)].symbol() != " ")
            );
        }
    }
    #[test]
    fn selection_extracts_clean_text_in_both_directions() {
        let theme = test_theme();
        let msg = DisplayMessage {
            id: 7,
            revision: 0,
            role: MessageRole::Assistant,
            label: String::new(),
            text: "Hello world from ExoFlow testing!".into(),
            expanded: false,
            tool_command: None,
            tool_path: None,
            tool_language: None,
            phase: None,
        };
        let rows = build_message_rows(&msg, theme, false, 18);
        assert!(rows.len() >= 2);
        let forward = extract_selected_transcript_text(
            &rows,
            TranscriptSelection {
                anchor: TranscriptPoint {
                    entry_id: 7,
                    entry_row: 0,
                    col: 6,
                },
                focus: TranscriptPoint {
                    entry_id: 7,
                    entry_row: 1,
                    col: 7,
                },
            },
        )
        .unwrap();
        let backward = extract_selected_transcript_text(
            &rows,
            TranscriptSelection {
                anchor: TranscriptPoint {
                    entry_id: 7,
                    entry_row: 1,
                    col: 7,
                },
                focus: TranscriptPoint {
                    entry_id: 7,
                    entry_row: 0,
                    col: 6,
                },
            },
        )
        .unwrap();
        assert_eq!(forward, backward);
        assert_eq!(forward, "world from ExoFlow");
    }

    #[test]
    fn command_palette_renders_floating_card_and_clears_background() {
        use ratatui::{Terminal, backend::TestBackend};

        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.push_message(DisplayMessage::new(
            MessageRole::Assistant,
            String::new(),
            "ZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZ\n".repeat(12),
        ));
        app.input = "/c".into();
        app.cursor = app.input.len();

        let backend = TestBackend::new(72, 20);
        let mut terminal = Terminal::new(backend).unwrap();
        let frame_res = terminal.draw(|frame| draw(frame, &mut app)).unwrap();

        let rendered_rows: Vec<String> = (0..20u16)
            .map(|y| {
                (0..72u16)
                    .map(|x| frame_res.buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect();
        let full_text = rendered_rows.join("\n");
        assert!(full_text.contains("╭─ Commands"));
        assert!(full_text.contains("/c ╮"));
        assert!(full_text.contains("▏ /chat"));
        assert!(full_text.contains("/clear"));
        assert!(full_text.contains("/context"));
        assert!(full_text.contains("/convo"));
        assert!(full_text.contains("[info]"));
        assert!(full_text.contains("[util]"));
        assert!(full_text.contains("[conf]"));
        assert!(full_text.contains("├─"));
        assert!(full_text.contains("─┤"));
        assert!(full_text.contains("↑↓ move · Tab/Enter complete · Esc close"));
        assert!(full_text.contains("/copy"));
        assert!(full_text.contains(&format!(
            "{}/{}",
            app.command_suggestions().len(),
            COMMANDS.len()
        )));

        // Verify background 'Z's do not bleed inside the popup interior.
        let top_row = rendered_rows
            .iter()
            .position(|row| row.contains("╭─ Commands"))
            .unwrap();
        let bot_row = rendered_rows
            .iter()
            .position(|row| row.contains("╰─"))
            .unwrap();
        for row in &rendered_rows[top_row..=bot_row] {
            let start = row.find(['╭', '│', '├', '╰']).unwrap();
            let end = row.rfind(['╮', '│', '┤', '╯']).unwrap();
            assert!(!row[start..end].contains('Z'));
        }
    }

    #[test]
    fn command_palette_renders_explicit_empty_state_for_unknown_command() {
        use ratatui::{Terminal, backend::TestBackend};

        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.input = "/ace".into();
        app.cursor = app.input.len();

        let backend = TestBackend::new(72, 20);
        let mut terminal = Terminal::new(backend).unwrap();
        let frame_res = terminal.draw(|frame| draw(frame, &mut app)).unwrap();

        let full_text: String = (0..20u16)
            .map(|y| {
                (0..72u16)
                    .map(|x| frame_res.buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(full_text.contains("╭─ Commands"));
        assert!(full_text.contains("/ace ╮"));
        assert!(full_text.contains("No matching commands."));
        assert!(full_text.contains("Pressing Enter will not send to the model."));
    }

    #[test]
    fn filesystem_path_does_not_open_command_palette() {
        use ratatui::{Terminal, backend::TestBackend};

        let mut app = App::new(
            "Ada".into(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.input = "/usr/bin".into();
        app.cursor = app.input.len();

        let backend = TestBackend::new(72, 20);
        let mut terminal = Terminal::new(backend).unwrap();
        let frame_res = terminal.draw(|frame| draw(frame, &mut app)).unwrap();

        let full_text: String = (0..20u16)
            .map(|y| {
                (0..72u16)
                    .map(|x| frame_res.buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!full_text.contains("╭─ Commands"));
        assert!(!full_text.contains("No matching commands."));
    }

    #[test]
    fn onboarding_username_screen_renders_blank_prompt_after_reset() {
        use ratatui::{Terminal, backend::TestBackend};

        let mut app = App::new(
            String::new(),
            Some("chatgpt-free".into()),
            None,
            false,
            false,
        );
        app.screen = Screen::OnboardingUsername;

        let backend = TestBackend::new(72, 20);
        let mut terminal = Terminal::new(backend).unwrap();
        let frame_res = terminal.draw(|frame| draw(frame, &mut app)).unwrap();

        let full_text: String = (0..20u16)
            .map(|y| {
                (0..72u16)
                    .map(|x| frame_res.buffer[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(full_text.contains("ExoFlow Setup"));
        assert!(full_text.contains("Welcome to ExoFlow!"));
        assert!(full_text.contains("Enter your name ›"));
    }
    #[test]
    fn approval_keeps_buttons_and_scrolls_to_the_last_argument() {
        use ratatui::{Terminal, backend::TestBackend};
        let mut app = App::new("Alex".into(), None, None, false, false);
        app.pending_permission = Some(format!("Shell\n{}final_arg", "long_argument ".repeat(95)));
        for (w, h) in [(38, 22), (82, 29), (26, 10)] {
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
            app.permission_scroll = u16::MAX;
            let f = terminal.draw(|f| draw(f, &mut app)).unwrap();
            let text = f
                .buffer
                .content
                .iter()
                .map(|v| v.symbol())
                .collect::<String>();
            assert!(text.contains("final_arg") || text.contains("final_"));
            assert!(text.contains("Y") && text.contains('N'));
            assert!(app.permission_scroll > 0 && app.permission_scroll < u16::MAX);
        }
    }
    #[test]
    fn transcript_shares_space_with_dashboard_after_submission_and_resize() {
        use ratatui::{Terminal, backend::TestBackend};
        let mut app = App::new("Alex".into(), None, None, false, false);
        for (w, h) in [(32, 14), (54, 24), (110, 36), (18, 8)] {
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            app.messages.clear();
            t.draw(|f| draw(f, &mut app)).unwrap();
            app.push_message(DisplayMessage::new(
                MessageRole::User,
                String::new(),
                "hello".into(),
            ));
            let f = t.draw(|f| draw(f, &mut app)).unwrap();
            let text = f
                .buffer
                .content
                .iter()
                .map(|c| c.symbol())
                .collect::<String>();
            assert_eq!(app.last_transcript_area.y, app.last_home_area.bottom());
            assert_eq!(text.matches("ExoFlow Agent").count(), usize::from(w >= 32));
            assert!(!text.contains("◆ ExoFlow Agent"));
            assert!(text.contains("hello"));
        }
    }
    #[test]
    fn every_tool_card_keeps_its_public_name_on_narrow_screens() {
        let mut tools = exoflow_sdk::tools::get_tool_definitions();
        tools.push(crate::terminal::goal::Goal::definition());
        tools.push(crate::terminal::subagents::planner_tool_definition(2));
        assert_eq!(tools.len(), 15);
        for tool in tools {
            let name = tool["function"]["name"].as_str().unwrap();
            assert!(name.ends_with("-exocore"), "{name}");
            let mut msg = DisplayMessage::new(
                MessageRole::Tool,
                exoflow_sdk::tools::local_name(name).into(),
                "Complete".into(),
            );
            msg.tool_path = Some("very/long/path/that/would/occupy/the/entire/row.md".into());
            for width in [38, 80] {
                let lines = message_lines(&msg, test_theme(), false, width);
                assert!(lines[0].to_string().contains(name));
                assert!(lines[0].width() <= width);
            }
        }
    }

    #[test]
    fn flat_tool_preview_and_expansion() {
        let mut msg = DisplayMessage::new(
            MessageRole::Tool,
            "shell".into(),
            "Failed · exit 17 · 10 ms\n界\n2\n3\n4\nlast".into(),
        );
        msg.tool_command = Some("cargo test".into());
        let draw = |expanded| {
            message_lines(&msg, test_theme(), expanded, 42)
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n")
        };
        let preview = draw(false);
        assert!(
            preview.contains("◆ shell-exocore")
                && preview.contains("exit 17")
                && preview.contains("界")
                && preview.contains("Ctrl+O")
        );
        assert!(!preview.contains("last") && draw(true).contains("last"));
    }
}

#[cfg(test)]
#[path = "snapshots.rs"]
mod snapshots;
