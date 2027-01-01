//! A conversation-owned checklist. Dependencies always point to earlier IDs.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub(super) struct Tasks(Vec<Task>);
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Task {
    title: String,
    state: State,
    after: Vec<usize>,
    worker: Option<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum State {
    Pending,
    Active,
    Completed,
    Blocked,
    Cancelled,
}
impl State {
    fn label(self) -> &'static str {
        match self {
            Self::Pending => "○ Pending",
            Self::Active => "● In progress",
            Self::Completed => "✓ Completed",
            Self::Blocked => "! Blocked",
            Self::Cancelled => "× Cancelled",
        }
    }
}
impl Tasks {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn progress(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        format!(
            "{}/{} tasks",
            self.0
                .iter()
                .filter(|v| v.state == State::Completed)
                .count(),
            self.0.len()
        )
    }
    pub(super) fn rows(&self) -> Vec<String> {
        self.0
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let mut line = format!("{}  {} · {}", i + 1, t.state.label(), t.title);
                if !t.after.is_empty() {
                    line.push_str(&format!(" · after {:?}", t.after))
                }
                if let Some(worker) = t.worker {
                    line.push_str(&format!(" · worker #{worker}"))
                }
                line
            })
            .collect()
    }
    fn change(&mut self, input: &str, workers: &[usize]) -> Result<(), String> {
        let (cmd, rest) = input
            .split_once(' ')
            .ok_or("Use /tasks add TITLE or /tasks start ID.")?;
        if cmd == "add" {
            let (title, after) = rest.rsplit_once(" | after ").unwrap_or((rest, ""));
            if title.trim().is_empty()
                || title.len() > 256
                || title.chars().any(char::is_control)
                || self.0.len() >= 128
            {
                return Err("Use a single line up to 256 bytes. Maximum 128 tasks.".into());
            }
            let mut deps = vec![];
            for part in after.split(',').filter(|s| !s.is_empty()) {
                let n = part
                    .trim()
                    .parse()
                    .ok()
                    .filter(|i| (1..=self.0.len()).contains(i))
                    .ok_or("Dependencies must refer to earlier tasks.")?;
                if !deps.contains(&n) {
                    deps.push(n)
                }
            }
            self.0.push(Task {
                title: title.trim().into(),
                state: State::Pending,
                after: deps,
                worker: None,
            });
            return Ok(());
        }
        let (id, arg) = rest.split_once(' ').unwrap_or((rest, ""));
        let n = id
            .parse::<usize>()
            .ok()
            .filter(|i| (1..=self.0.len()).contains(i))
            .ok_or("Unknown task ID.")?;
        if cmd == "assign" {
            let worker = arg
                .trim_start_matches('#')
                .parse::<usize>()
                .ok()
                .filter(|i| workers.contains(i))
                .ok_or("Choose a worker ID from /subagent.")?;
            self.0[n - 1].worker = Some(worker);
            return Ok(());
        }
        let state = match cmd {
            "start" => State::Active,
            "done" => State::Completed,
            "block" => State::Blocked,
            "cancel" => State::Cancelled,
            "pending" => State::Pending,
            _ => return Err("Use start, done, block, pending, cancel or assign.".into()),
        };
        if !arg.is_empty() {
            return Err("Expected a single task ID.".into());
        }
        if matches!(state, State::Active | State::Completed)
            && self.0[n - 1].after.iter().any(|id| {
                id.checked_sub(1)
                    .and_then(|v| self.0.get(v))
                    .is_none_or(|v| v.state != State::Completed)
            })
        {
            return Err("Finish dependencies first.".into());
        }
        if state != State::Completed
            && self.0.iter().any(|v| {
                v.after.contains(&n) && matches!(v.state, State::Completed | State::Active)
            })
        {
            return Err("Reopen dependent tasks first.".into());
        }
        self.0[n - 1].state = state;
        Ok(())
    }
}
impl App {
    pub(super) fn tasks_command(&mut self, arg: &str) {
        if !arg.is_empty() {
            let ids = self.workers.iter().map(|w| w.id).collect::<Vec<_>>();
            if let Err(e) = self.tasks.change(arg, &ids) {
                self.push_error(e);
                return;
            }
            self.persist_session();
            self.push_info(self.tasks.progress());
            return;
        }
        if self.tasks.is_empty() {
            self.open_picker(
                PickerKind::Tasks,
                "Enter to add a task",
                vec!["No tasks yet".into()],
                false,
            );
            return;
        }
        self.open_picker(
            PickerKind::Tasks,
            format!("{} · Enter change status", self.tasks.progress()),
            self.tasks.rows(),
            false,
        );
    }
    pub(super) fn task_actions(&mut self, row: &str) {
        if self.tasks.is_empty() {
            if self.input.is_empty() {
                self.insert_text("/tasks add ", false);
            } else {
                self.status = "Use /tasks add TITLE".into();
            }
            return;
        }
        let Some(id) = row.split_whitespace().next() else {
            return;
        };
        let rows = ["start", "block", "pending", "cancel", "done"]
            .map(|s| format!("{s} {id}"))
            .into();
        self.open_picker(
            PickerKind::TaskAction,
            "Choose status · done confirms completed work",
            rows,
            false,
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dependencies_and_worker_assignments_survive_storage() {
        let mut t = Tasks::default();
        assert!(t.change("add wrong | after 1", &[]).is_err());
        t.change("add read", &[]).unwrap();
        t.change("add test | after 1", &[]).unwrap();
        assert!(t.change("done 2", &[]).is_err());
        t.change("done 1", &[]).unwrap();
        t.change("start 2", &[]).unwrap();
        assert!(t.change("pending 1", &[]).is_err());
        assert!(t.change("assign 2 4", &[]).is_err());
        t.change("assign 2 4", &[4]).unwrap();
        assert_eq!(t.progress(), "1/2 tasks");
        let mut s =
            session::session_from("sample".into(), "test", std::path::Path::new("."), vec![]);
        s.tasks = t.clone();
        let restored: session::Session =
            serde_json::from_value(serde_json::to_value(s).unwrap()).unwrap();
        assert_eq!(restored.tasks, t);
    }
}
