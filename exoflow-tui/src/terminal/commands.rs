//! Search and dispatch metadata shared by the slash palette and command browser.
use super::{App, COMMANDS, CommandSpec, Picker, PickerKind};

fn fuzzy(needle: &str, text: &str) -> Option<usize> {
    let mut chars = text.char_indices();
    let mut cost = 0;
    for c in needle.chars() {
        cost += chars.find(|(_, v)| v.eq_ignore_ascii_case(&c))?.0;
    }
    Some(cost)
}
pub fn matches(query: &str) -> Vec<&'static CommandSpec> {
    let query = query.trim().trim_start_matches('/').to_ascii_lowercase();
    let mut hits = Vec::new();
    for spec in COMMANDS {
        let mut score = None;
        for name in std::iter::once(&spec.name).chain(spec.aliases) {
            let name = &name[1..];
            let rank = if name == query {
                Some(0)
            } else if name.starts_with(&query) {
                Some(1)
            } else {
                fuzzy(&query, name).map(|n| n + 10)
            };
            if let Some(n) = rank {
                score = Some(score.unwrap_or(n).min(n));
            }
        }
        if let Some(n) = score.or_else(|| {
            (spec.description.to_ascii_lowercase().contains(&query)
                || spec.category.contains(&query))
            .then_some(999)
        }) {
            hits.push((n, spec));
        }
    }
    hits.sort_by_key(|(n, _)| *n);
    hits.into_iter().map(|(_, s)| s).collect()
}

impl Picker {
    pub(super) fn filter_commands(&mut self) {
        self.options = matches(&self.query)
            .into_iter()
            .map(|s| s.name.into())
            .collect();
        self.selected = 0;
    }
    pub(super) fn display(&self, name: &str) -> String {
        if self.kind == PickerKind::Commands
            && let Some(spec) = COMMANDS.iter().find(|v| v.name == name)
        {
            return format!("{name:<12}  {}  ·  {}", spec.description, spec.category);
        }
        name.to_owned()
    }
}
impl App {
    pub(super) fn change_mode(&mut self, argument: &str) {
        let plan = match argument.trim().to_ascii_lowercase().as_str() {
            "" => !self.next_plan_mode.unwrap_or(self.plan_mode),
            "agent" => false,
            "plan" => true,
            _ => {
                self.push_error("Use /mode agent or /mode plan.".into());
                return;
            }
        };
        // The active turn keeps its original tool grants, including when a
        // user requests Agent while an inspection is still read-only.
        if self.is_loading {
            self.next_plan_mode = (plan != self.plan_mode).then_some(plan);
            return;
        }
        self.plan_mode = plan;
        self.status = if self.plan_mode {
            "Plan mode · Read only"
        } else {
            "Agent mode"
        }
        .into();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lookup() {
        assert_eq!(matches("mdl")[0].name, "/model");
        assert_eq!(matches("/stats")[0].name, "/chat");
        assert!(matches("permissions").iter().any(|s| s.name == "/access"));
        assert!(matches("nonexistent-command").is_empty());
        let mut unique = std::collections::HashSet::new();
        for spec in COMMANDS {
            for name in std::iter::once(&spec.name).chain(spec.aliases) {
                assert!(unique.insert(name), "{name}");
                assert_eq!(
                    super::super::dispatch_slash(name),
                    super::super::SlashResult::Handled
                );
            }
        }
    }
}
