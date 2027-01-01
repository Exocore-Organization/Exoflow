//! One coordinate system for the viewport, copying, and activation.
//! Summary rows outside the viewport need an identity, not formatted spans.
use super::*;
use crate::terminal::activity::{Group, Item, Prefs};

#[derive(PartialEq, Eq)]
pub(super) struct Key {
    width: u16,
    revision: u64,
    stream: u64,
    theme: String,
    prefs: Prefs,
    full: bool,
}

fn blank(id: u64, entry_row: usize) -> TranscriptRow {
    TranscriptRow {
        line: Line::default(),
        entry_id: Some(id),
        entry_row,
        selectable_start: 0,
        plain_text: String::new(),
        plain_width: 0,
        hard_break_before: true,
        soft_space_before: false,
        is_padding: false,
    }
}

fn assistant(text: &str, id: u64, theme: Theme, width: usize, prefs: Prefs) -> Vec<TranscriptRow> {
    let mut rows = Vec::new();
    let pad = if width > 3 { 2 } else { 0 };
    let bullet = if prefs.ascii { "* " } else { "• " };
    let text = crate::terminal::logger::strip_terminal_sequences(text);
    for line in markdown_lines(&text, theme, width - pad, prefs.ascii) {
        for mut w in wrap_styled_line(&line, width - pad) {
            if pad > 0 {
                let prefix = if rows.is_empty() { bullet } else { "  " };
                w.line
                    .spans
                    .insert(0, Span::styled(prefix, Style::default().fg(theme.muted)));
            }
            rows.push(TranscriptRow {
                line: w.line,
                entry_id: Some(id),
                entry_row: rows.len(),
                selectable_start: pad,
                plain_text: w.plain,
                plain_width: w.width,
                hard_break_before: w.hard_break_before,
                soft_space_before: w.soft_space_before,
                is_padding: false,
            });
        }
    }
    rows
}

// Only open calls have entries. Move spans from the previous layout when
// a sibling changes, without retaining another copy of a large tool output.
pub(super) type Details = HashMap<u64, (u64, std::ops::Range<usize>)>;

struct Reflow<'a> {
    old_rows: &'a mut [TranscriptRow],
    previous: Details,
    current: Details,
    positions: &'a mut Vec<(usize, Item)>,
    theme: Theme,
    width: usize,
    syntax: bool,
}

impl Reflow<'_> {
    fn group(&mut self, rows: &mut Vec<TranscriptRow>, group: &Group, gid: u64) {
        self.positions.push((rows.len(), Item::parent(gid)));
        rows.push(blank(gid, 0));
        if !group.open {
            return;
        }
        for (index, call) in group.calls.iter().enumerate() {
            self.positions.push((
                rows.len(),
                Item {
                    group: gid,
                    child: Some(index),
                },
            ));
            let message = &call.message;
            rows.push(blank(message.id, 0));
            if !message.expanded {
                continue;
            }
            let start = rows.len();
            if let Some((revision, range)) = self.previous.remove(&message.id)
                && revision == message.revision
                && let Some(prior) = self.old_rows.get_mut(range)
            {
                rows.extend(prior.iter_mut().map(|r| std::mem::replace(r, blank(0, 0))));
            } else {
                rows.extend(details::build(message, self.theme, self.width, self.syntax));
            }
            self.current
                .insert(message.id, (message.revision, start..rows.len()));
        }
    }
}

fn header(
    group: &Group,
    item: Item,
    width: usize,
    theme: Theme,
    prefs: Prefs,
    focus: bool,
    tick: Option<usize>,
) -> TranscriptRow {
    let (id, open, running, failed) = if let Some(i) = item.child {
        let c = &group.calls[i];
        (
            c.message.id,
            c.message.expanded,
            c.running,
            c.message.role == MessageRole::Error,
        )
    } else {
        (
            item.group,
            group.open,
            !group.running.is_empty(),
            group.failed > 0,
        )
    };
    let base = if width < 40 {
        1
    } else if prefs.minimal {
        2
    } else {
        4
    };
    let indent = (base + if item.child.is_some() { 2 } else { 0 }).min(width.saturating_sub(4));
    let icon = match (prefs.ascii, open) {
        (true, true) => "v",
        (true, false) => ">",
        (false, true) => "▾",
        (false, false) => "▸",
    };
    let arrow = if running && let Some(tick) = tick {
        let frames: &[&str] = if prefs.ascii {
            &["|", "/", "-", "\\"]
        } else {
            &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧"]
        };
        frames[tick % frames.len()]
    } else {
        icon
    };
    let room = width.saturating_sub(indent + 2);
    let title = if let Some(i) = item.child {
        group.calls[i].title(prefs, room)
    } else {
        group.title(prefs, room)
    };
    let mut plain = crate::ui::r#box::fit(&title, room);
    if prefs.ascii {
        plain = plain.replace('…', ".").replace('·', "-");
    }
    let fg = if failed {
        theme.error
    } else if focus {
        theme.highlight
    } else if running {
        theme.accent
    } else {
        theme.muted
    };
    let mut style = Style::default().fg(fg);
    if focus {
        style = style.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
    }
    let marker = if width == 1 {
        arrow.to_owned()
    } else {
        format!("{}{arrow} ", " ".repeat(indent))
    };
    let mut row = blank(id, 0);
    row.selectable_start = marker.width();
    row.plain_width = plain.width();
    row.line = Line::from(vec![
        Span::styled(
            marker,
            Style::default().fg(if focus { theme.highlight } else { fg }),
        ),
        Span::styled(plain.clone(), style),
    ]);
    row.plain_text = plain;
    row
}

fn rebuild(app: &mut App, theme: Theme, key: Key) {
    let width = key.width as usize;
    let prefs = key.prefs;
    let mut rows = Vec::new();
    if app
        .render_cache
        .layout
        .as_ref()
        .is_some_and(|old| old.prefs.ascii != key.prefs.ascii)
    {
        app.render_cache.messages.clear();
    }
    app.activity.positions.clear();
    let valid = app.render_cache.layout.as_ref().is_some_and(|last| {
        last.width == key.width && last.theme == key.theme && last.prefs.syntax == prefs.syntax
    });
    let mut reflow = Reflow {
        old_rows: &mut app.last_transcript_rows,
        previous: if valid {
            std::mem::take(&mut app.render_cache.details)
        } else {
            Details::new()
        },
        current: Details::new(),
        positions: &mut app.activity.positions,
        theme,
        width,
        syntax: prefs.syntax,
    };
    app.render_cache.retain_messages(&app.messages);
    for (index, message) in app.messages.iter().enumerate() {
        if index > 0
            && (!prefs.compact
                || (app.messages[index - 1].role != MessageRole::User
                    && !app.activity.groups.contains_key(&message.id)))
        {
            rows.push(blank(app.messages[index - 1].id, usize::MAX));
        }
        if let Some(group) = app.activity.groups.get(&message.id) {
            reflow.group(&mut rows, group, message.id);
        } else {
            let cache = &mut app.render_cache.messages;
            let hit = cache.get(&message.id).is_some_and(|c| {
                c.revision == message.revision
                    && c.width == key.width
                    && c.theme_name == key.theme
                    && c.expand_all == key.full
                    && c.expanded == message.expanded
            });
            if !hit {
                let built = if message.role == MessageRole::Assistant {
                    assistant(&message.text, message.id, theme, width, prefs)
                } else {
                    build_message_rows(message, theme, key.full, width)
                };
                if cache.len() >= 400 {
                    cache.clear();
                }
                cache.insert(
                    message.id,
                    CachedMessageRows {
                        revision: message.revision,
                        width: key.width,
                        theme_name: key.theme.clone(),
                        expand_all: key.full,
                        expanded: message.expanded,
                        rows: built,
                    },
                );
            }
            rows.extend(cache[&message.id].rows.iter().cloned());
        }
    }
    app.render_cache.details = reflow.current;
    app.last_transcript_rows = rows;
    app.render_cache.layout = Some(key);
}

pub(super) fn layout(app: &mut App, area: Rect, theme: Theme) -> usize {
    let prefs = Prefs::read(&app.settings);
    let key = Key {
        width: area.width,
        revision: app.activity.revision,
        theme: app.theme_name.clone(),
        stream: app.streaming_revision,
        prefs,
        full: app.show_full_outputs,
    };
    let old_top = app
        .last_transcript_max_scroll
        .saturating_sub(app.transcript_scroll);
    let changed = app.render_cache.layout.as_ref() != Some(&key);
    let mut anchor = app.activity.anchor.take();
    if (changed
        || app
            .last_transcript_rows
            .len()
            .saturating_sub(area.height as usize)
            != app.last_transcript_max_scroll)
        && anchor.is_none()
        && app.transcript_scroll != 0
        && let Some(row) = app.last_transcript_rows.get(old_top)
        && let Some(id) = row.entry_id
    {
        anchor = Some((id, row.entry_row, 0));
    }
    if changed {
        let only_stream = app.render_cache.layout.as_ref().is_some_and(|k| {
            k.width == key.width
                && k.revision == key.revision
                && k.prefs == key.prefs
                && k.theme == key.theme
                && k.full == key.full
        });
        if only_stream {
            app.last_transcript_rows
                .truncate(app.render_cache.static_rows);
            app.render_cache.layout = Some(key);
        } else {
            rebuild(app, theme, key);
            app.render_cache.static_rows = app.last_transcript_rows.len();
        }
        if prefs.smooth && !app.streaming.is_empty() {
            if let Some(previous) = app.messages.last()
                && (!prefs.compact || previous.role != MessageRole::User)
            {
                app.last_transcript_rows
                    .push(blank(previous.id, usize::MAX));
            }
            app.last_transcript_rows.extend(assistant(
                &app.streaming,
                STREAMING_ENTRY_ID,
                theme,
                area.width as usize,
                prefs,
            ));
        }
    }
    let height = area.height as usize;
    let max = app.last_transcript_rows.len().saturating_sub(height);
    let mut top = max.saturating_sub(app.transcript_scroll);
    if let Some((id, line, offset)) = anchor
        && let Some(index) = app
            .last_transcript_rows
            .iter()
            .position(|r| r.entry_id == Some(id) && r.entry_row == line)
    {
        top = index.saturating_sub(offset).min(max);
    }
    if let Some(reveal) = app.activity.reveal.take()
        && let Some(&(i, _)) = app.activity.positions.iter().find(|(_, v)| *v == reveal)
    {
        if i < top {
            top = i;
        }
        if i >= top + height {
            top = i.saturating_sub(height - 1);
        }
    }
    app.last_transcript_max_scroll = max;
    app.transcript_scroll = max - top;
    app.activity.visible.clear();
    app.activity.visible.resize(height, None);
    let first = app
        .activity
        .positions
        .partition_point(|(row, _)| *row < top);
    let tick = app.motion().then(|| {
        app.working_since
            .map_or(0, |t| t.elapsed().as_millis() as usize / 100)
    });
    for &(row, item) in &app.activity.positions[first..] {
        if row >= top + height {
            break;
        }
        app.activity.visible[row - top] = Some(item);
        let focus = app.activity.focus == Some(item) || app.activity.hover == Some(item);
        app.last_transcript_rows[row] = header(
            &app.activity.groups[&item.group],
            item,
            area.width as usize,
            theme,
            prefs,
            focus,
            tick,
        );
    }
    top
}
