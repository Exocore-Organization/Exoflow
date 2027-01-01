//! Bounded, read-only transcript views for independent workers.
use super::*;
use exoflow_sdk::usage::Usage;

pub(super) enum Update {
    Register(String, CancellationToken),
    State(String, String),
    Turn(String, Usage),
    Tool(String, String),
    Result(String),
}
pub(super) struct Worker {
    pub(super) id: usize,
    objective: String,
    state: String,
    start: Instant,
    done: Option<Duration>,
    stop: CancellationToken,
    lines: VecDeque<String>,
    calls: usize,
    usage: Usage,
}
impl Worker {
    pub(super) fn row(&self) -> String {
        let label = subagents::summarize_task(&self.objective);
        format!(
            "#{} {} · {} · {}s · {} tools · {} tokens",
            self.id,
            self.state,
            label,
            self.done.unwrap_or_else(|| self.start.elapsed()).as_secs(),
            self.calls,
            self.usage.label()
        )
    }
    fn append(&mut self, role: &str, text: &str) {
        let clean = logger::strip_terminal_sequences(text);
        if !clean.trim().is_empty() {
            self.lines.push_back(format!(
                "{role} · {}",
                clean.chars().take(8192).collect::<String>()
            ));
        }
        while self.lines.len() > 40 {
            self.lines.pop_front();
        }
    }
}
impl App {
    pub(super) fn worker_event(&mut self, id: usize, event: Update) {
        if let Update::Register(objective, stop) = event {
            while self.workers.len() >= 32 {
                self.workers.pop_front();
            }
            self.workers.push_back(Worker {
                id,
                objective,
                state: "Queued".into(),
                start: Instant::now(),
                done: None,
                stop,
                lines: VecDeque::new(),
                calls: 0,
                usage: Default::default(),
            });
        } else if let Some(worker) = self.workers.iter_mut().find(|w| w.id == id) {
            match event {
                Update::State(state, detail) => {
                    if matches!(state.as_str(), "Completed" | "Failed" | "Cancelled") {
                        worker.done = Some(worker.start.elapsed())
                    }
                    worker.append(&state, &detail);
                    worker.state = state
                }
                Update::Turn(text, usage) => {
                    worker.usage.accumulate(usage);
                    worker.append("Assistant", &text);
                }
                Update::Tool(name, text) => {
                    worker.calls += 1;
                    worker.append(&name, &text);
                }
                Update::Result(text) => worker.append("Result", &text),
                _ => {}
            }
        }
        if let Some(p) = self.picker.as_mut()
            && p.kind == PickerKind::Agents
        {
            p.options = self.workers.iter().rev().map(Worker::row).collect();
            p.selected = p.selected.min(p.options.len().saturating_sub(1))
        }
    }
    pub(super) fn handle_subagents_command(&mut self, argument: &str) {
        if let Some(id) = argument
            .strip_prefix("stop ")
            .and_then(|n| n.trim_start_matches('#').parse::<usize>().ok())
        {
            if let Some(w) = self.workers.iter().find(|w| w.id == id && w.done.is_none()) {
                w.stop.cancel();
                self.status = format!("Cancelling worker #{id}");
            } else {
                self.push_error("No active worker for that ID.".into())
            }
            return;
        }
        if !argument.is_empty() {
            self.push_info("Use /subagent to inspect workers. Manage defaults with /settings subagentCount and /settings subagentEnabled.".into());
            return;
        }
        let mut rows: Vec<_> = self.workers.iter().rev().map(Worker::row).collect();
        if rows.is_empty() {
            rows.push("No workers in this session · Enter for settings".into())
        }
        self.open_picker(PickerKind::Agents, "Subagents · Enter inspect", rows, false)
    }
    pub(super) fn inspect_agent(&mut self, row: &str) {
        let Some(id) = row
            .split_whitespace()
            .next()
            .and_then(|w| w.trim_start_matches('#').parse::<usize>().ok())
        else {
            self.handle_command("/settings");
            return;
        };
        let Some(worker) = self.workers.iter().find(|w| w.id == id) else {
            return;
        };
        let mut lines = vec![worker.row(), format!("Assignment · {}", worker.objective)];
        lines.extend(
            worker
                .lines
                .iter()
                .flat_map(|v| v.lines())
                .map(str::to_owned),
        );
        self.open_picker(
            PickerKind::Inspect,
            format!("Worker #{id} · /subagent stop {id}"),
            lines,
            false,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_worker_lifetimes_and_inspection() {
        let mut app = App::new("Ada".into(), None, None, false, false);
        let parent = CancellationToken::new();
        for id in 1..=2 {
            app.worker_event(
                id,
                Update::Register(format!("Task {id}"), parent.child_token()),
            )
        }
        app.worker_event(
            1,
            Update::Turn(
                "hello".into(),
                Usage {
                    total: 5,
                    ..Default::default()
                },
            ),
        );
        app.submit("/subagent".into());
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
        app.picker_ignore_enter_until = None;
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(
            app.picker
                .as_ref()
                .unwrap()
                .options
                .iter()
                .any(|v| v.contains("hello"))
        );
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        app.submit("/subagents stop 1".into());
        assert!(
            app.workers[0].stop.is_cancelled()
                && !app.workers[1].stop.is_cancelled()
                && !parent.is_cancelled()
        );
        assert!(app.history.is_empty());
    }
}
