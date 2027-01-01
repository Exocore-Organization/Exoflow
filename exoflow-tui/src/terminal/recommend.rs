//! Suggestions are local. Nothing is installed or connected by this picker.
use super::*;
fn relevant(name: &str, prompt: &str) -> bool {
    let s = prompt.to_ascii_lowercase();
    if s.contains('@')
        || ["don't ", "do not ", "without ", "huwag "]
            .iter()
            .any(|x| s.contains(x))
    {
        return false;
    }
    let words = s
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .collect::<Vec<_>>();
    let action = [
        "create", "open", "edit", "trim", "render", "animate", "search", "review", "check",
        "inspect", "use", "add", "apply", "gumawa", "i-edit", "gawa", "ayusin",
    ]
    .iter()
    .any(|v| words.contains(v));
    action
        && ((name.len() >= 4 && words.contains(&name))
            || (name == "exomotion"
                && (["video", "timeline", "keyframe"]
                    .iter()
                    .any(|v| words.contains(v))
                    || s.contains("motion graphics"))))
}
impl App {
    pub(super) fn recommend(&mut self, prompt: &str) -> bool {
        if self.read_only()
            || self.running_goal
            || prompt.contains('@')
            || self.is_loading
            || self.model.is_empty()
        {
            return false;
        }
        let muted = |name: &str| {
            self.dismissed.contains(name)
                || self.settings["dismissedPlugins"]
                    .as_array()
                    .is_some_and(|v| v.iter().any(|k| k == name))
        };
        let servers = self.settings["mcpServers"].as_object();
        let plugin = servers
            .into_iter()
            .flatten()
            .find(|(name, _)| {
                plugins::valid_name(name)
                    && !muted(name)
                    && relevant(name, prompt)
                    && self.plugin_health.available(name)
                    && !self.settings["disabledMcp"]
                        .as_array()
                        .is_some_and(|v| v.iter().any(|s| s == *name))
            })
            .map(|(name, entry)| {
                (
                    name.clone(),
                    if self.access_mode() == access::Mode::Full {
                        "MCP · calls run without prompts"
                    } else if entry["builtin"] == true {
                        "Local MCP · approve each tool"
                    } else {
                        "Configured MCP · approve each tool"
                    },
                )
            });
        let choice = plugin.or_else(|| {
            if self.active_skill_count == 0 {
                return None;
            }
            self.skill_files()
                .into_iter()
                .filter(|(_, enabled, project)| *enabled && !*project)
                .map(|(file, _, _)| file.trim_end_matches(".md").to_owned())
                .find(|name| {
                    plugins::valid_name(name)
                        && !muted(name)
                        && servers.is_none_or(|v| !v.contains_key(name))
                        && relevant(name, prompt)
                })
                .map(|name| (name, "Installed skill · share instructions with model"))
        });
        let Some((name, label)) = choice else {
            return false;
        };
        self.recommendation = Some((name.clone(), prompt.into()));
        self.open_picker(
            PickerKind::Recommend,
            format!("Use @{name}? · {label}"),
            vec![
                "Continue without plugin".into(),
                format!("Use @{name} for this request"),
                "Don't suggest again".into(),
            ],
            false,
        );
        true
    }
    pub(super) fn recommendation_answer(&mut self, answer: Option<&str>) {
        let Some((name, prompt)) = self.recommendation.take() else {
            return;
        };
        let Some(answer) = answer else {
            self.input = prompt;
            self.cursor = self.input.len();
            return;
        };
        if answer.starts_with("Use @") {
            self.submit(format!("@{name} {prompt}"));
            return;
        }
        if answer.starts_with("Don't") {
            let mut list = self.settings["dismissedPlugins"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            list.push(json!(name));
            self.set_setting("dismissedPlugins", json!(list));
        }
        self.dismissed.insert(name);
        self.submit_without_recommendation(prompt);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn suggests_only_relevant_available_tools() {
        assert!(relevant("exomotion", "Trim this video"));
        assert!(!relevant("exomotion", "explain a video codec"));
        assert!(!relevant("exomotion", "edit video without effects"));
        assert!(!relevant("exomotion", "@another edit video"));
        let mut app = App::new(
            "Ada".into(),
            Some("custom/sample".into()),
            None,
            false,
            false,
        );
        app.settings = json!({"mcpServers":{"exomotion":{"builtin":true}}});
        assert!(!app.recommend("Edit this video"));
        app.plugin_result("exomotion".into(), Ok(vec!["project_open".into()]));
        assert!(app.recommend("Edit this video"));
        app.recommendation_answer(None);
        assert_eq!(app.input, "Edit this video");
        app.dismissed.insert("exomotion".into());
        assert!(!app.recommend("Edit this video"));
    }
}
