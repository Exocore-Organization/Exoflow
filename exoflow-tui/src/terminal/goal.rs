//! Explicit bounded goal runs. A restored objective never auto-starts on launch.
use super::*;
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Goal {
    objective: String,
    criteria: String,
    progress: String,
    remaining: String,
    blockers: String,
    next: String,
    state: String,
}
impl Goal {
    pub fn display(&self) -> String {
        format!(
            "Goal · {}\n{}\nSuccess criteria · {}\nProgress · {}\nRemaining · {}\nBlockers · {}\nNext · {}",
            self.state,
            self.objective,
            self.criteria,
            self.progress,
            self.remaining,
            self.blockers,
            self.next
        )
    }
    pub fn update(&mut self, input: &Value) -> Result<bool, String> {
        let read = |key: &str| {
            input[key]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 2048)
                .map(str::to_owned)
                .ok_or_else(|| format!("Invalid goal field {key}"))
        };
        let state = match input["state"].as_str() {
            Some("working") => "In progress",
            Some("blocked") => "Blocked",
            Some("complete") => "Completion reported",
            _ => return Err("Expected working, blocked or complete".into()),
        };
        let (progress, remaining, blockers, next) = (
            read("progress")?,
            read("remaining")?,
            read("blockers")?,
            read("next")?,
        );
        self.progress = progress;
        self.remaining = remaining;
        self.blockers = blockers;
        self.next = next;
        self.state = state.into();
        Ok(state != "In progress")
    }
    pub fn definition() -> Value {
        json!({"type":"function","function":{"name":exoflow_sdk::tools::wire_name("goal_progress"),"description":"Report verified goal progress. Use complete only with evidence in progress. Blocked or complete ends this run. Call alone after any project tools finish.","parameters":{"type":"object","required":["progress","remaining","blockers","next","state"],"properties":{"progress":{"type":"string"},"remaining":{"type":"string"},"blockers":{"type":"string"},"next":{"type":"string"},"state":{"type":"string","enum":["working","blocked","complete"]}}}}})
    }
}
impl App {
    pub(super) fn goal_command(&mut self, argument: &str) {
        if argument.is_empty() {
            self.push_info(self.goal.as_ref().map(Goal::display).unwrap_or_else(||"Use /goal objective | success criteria. Resume with /goal resume or end with /goal cancel.".into()));
            return;
        }
        if argument == "cancel" {
            if self.running_goal
                && let Some(c) = &self.cancellation
            {
                c.cancel()
            }
            self.running_goal = false;
            self.goal = None;
            self.persist_session();
            self.status = "Goal cancelled".into();
            return;
        }
        if self.is_loading || self.plan_mode || self.model.is_empty() {
            self.push_error("Start a goal from idle Agent mode with a model selected.".into());
            return;
        }
        if argument != "resume" {
            let (objective, criteria) = argument.split_once('|').unwrap_or((argument, argument));
            if objective.trim().is_empty() || criteria.trim().is_empty() || argument.len() > 4096 {
                self.push_error("Use /goal objective | success criteria within 4096 bytes.".into());
                return;
            }
            self.goal = Some(Goal {
                objective: objective.trim().into(),
                criteria: criteria.trim().into(),
                ..Default::default()
            })
        }
        let Some(goal) = self.goal.as_mut() else {
            self.push_error("No saved goal.".into());
            return;
        };
        goal.state = "In progress".into();
        let request = format!(
            "Work toward the following objective. Verify the outcome against the success criteria.\n{}",
            goal.display()
        );
        self.running_goal = true;
        self.submit(request);
        if !self.is_loading {
            self.running_goal = false
        }
    }
    pub(super) fn finish_goal(&mut self) {
        if self.running_goal
            && let Some(g) = self.goal.as_mut()
            && g.state == "In progress"
        {
            g.state = "Paused".into();
            self.push_info("Goal paused · inspect with /goal or continue with /goal resume.".into())
        }
        self.running_goal = false;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_progress_does_not_complete_goal() {
        let mut goal = Goal {
            objective: "review".into(),
            ..Default::default()
        };
        assert!(goal.update(&json!({"state":"complete"})).is_err());
        assert!(goal.update(&json!({"state":"blocked","progress":"read","blockers":"offline","remaining":"test","next":"retry"})).unwrap());
        let restored: Goal = serde_json::from_value(serde_json::to_value(goal).unwrap()).unwrap();
        assert!(restored.display().contains("offline"));
    }
}
