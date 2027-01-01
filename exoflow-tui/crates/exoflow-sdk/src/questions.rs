//! Structured questions shared by native and text-only tool adapters.
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Question {
    #[serde(alias = "prompt", alias = "text")]
    pub question: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default, alias = "recommendedOption", alias = "recommended_option")]
    pub recommended: Option<String>,
    #[serde(
        default,
        alias = "multiSelect",
        alias = "multi_select",
        alias = "isMultiSelect",
        alias = "multiple"
    )]
    pub is_multi_select: bool,
    #[serde(default)]
    pub confirmation: bool,
}
pub fn properties() -> Value {
    let mut fields = json!({
        "question":{"type":"string","description":"One question. Use questions instead for a related group."},
        "description":{"type":"string","description":"Brief context for this choice"},
        "options":{"type":"array","maxItems":12,"items":{"type":"string"},"description":"Omit for free text"},
        "recommended":{"type":"string","description":"Exact option label, when useful"},
        "is_multi_select":{"type":"boolean"},
        "confirmation":{"type":"boolean","description":"Ask for a yes or no answer. Omit options."}
    });
    let item = json!({"type":"object","properties":fields,"required":["question"]});
    fields["questions"] = json!({"type":"array","items":item,"minItems":1,"maxItems":6});
    fields
}
impl Question {
    fn from_item(value: &Value) -> Result<Self, &'static str> {
        let mut item = match value {
            Value::String(label) => json!({"question":label}),
            Value::Object(_) => value.clone(),
            _ => return Err("Provide a question with text and optional choices."),
        };
        if item["options"].is_null() {
            if item["choices"].is_null() {
                item["options"] = json!([]);
            } else {
                item["options"] = item["choices"].take();
            }
        }
        let choices = item["options"]
            .as_array_mut()
            .filter(|v| v.len() <= 12)
            .ok_or("Provide at most 12 choices as an array.")?;
        // Object choices are common in provider-native questionnaires.
        // Keep their labels as answer values, with details visible as context.
        let mut details = Vec::new();
        for choice in choices {
            if choice.is_object() {
                let label = ["label", "text", "value"]
                    .iter()
                    .find_map(|key| choice[*key].as_str())
                    .ok_or("Each option needs a text label.")?;
                if let Some(detail) = choice["description"].as_str().filter(|s| !s.is_empty()) {
                    details.push(format!("{label} — {detail}"));
                }
                *choice = json!(label);
            }
        }
        let mut q: Self = serde_json::from_value(item)
            .map_err(|_| "Provide question text and optional string choices.")?;
        if !details.is_empty() {
            if !q.description.is_empty() {
                details.insert(0, q.description);
            }
            q.description = details.join(" · ");
        }
        Ok(q)
    }

    pub fn parse(input: &Value) -> Result<Vec<Self>, &'static str> {
        let values = match input.get("questions") {
            None | Some(Value::Null) => std::slice::from_ref(input),
            Some(Value::Array(v)) if (1..=6).contains(&v.len()) => v.as_slice(),
            _ => return Err("Provide one question or a group of 1 to 6 questions."),
        };
        // Some providers include a group introduction in the top-level
        // question. Show it once, without inventing an extra answer for it.
        let mut intro = Vec::new();
        if input["questions"].is_array() {
            if ["options", "choices", "recommended"]
                .iter()
                .any(|k| !input[*k].is_null())
                || input["confirmation"] == true
            {
                return Err("Put choices inside each group question.");
            }
            for key in ["question", "description"] {
                if !input[key].is_null() {
                    let text = input[key]
                        .as_str()
                        .ok_or("Use plain text for the group introduction.")?;
                    if !text.is_empty() {
                        intro.push(text.to_owned());
                    }
                }
            }
        }
        let mut questions = vec![];
        for value in values {
            let mut q = Self::from_item(value)?;
            if questions.is_empty() && !intro.is_empty() {
                intro.retain(|s| *s != q.question && *s != q.description);
                if !q.description.is_empty() {
                    intro.push(q.description.clone());
                }
                let description = intro.join(" ");
                intro.clear();
                q.description = description;
            }
            if q.question.trim().is_empty()
                || q.question.len() > 512
                || q.description.len() > 512
                || q.options.len() > 12
                || q.question
                    .chars()
                    .chain(q.description.chars())
                    .any(char::is_control)
            {
                return Err("Keep questions and descriptions short and printable.");
            }
            if q.confirmation {
                if q.is_multi_select || !q.options.is_empty() || q.recommended.is_some() {
                    return Err("Confirmations cannot specify choices or defaults.");
                }
                q.options = vec!["No".into(), "Yes".into()];
            }
            if (q.is_multi_select && q.options.is_empty())
                || q.options.iter().enumerate().any(|(i, s)| {
                    s.trim().is_empty()
                        || s.len() > 160
                        || s.chars().any(char::is_control)
                        || s.trim().eq_ignore_ascii_case("skip")
                        || q.options[..i].contains(s)
                })
                || q.recommended
                    .as_ref()
                    .is_some_and(|v| !q.options.contains(v))
            {
                return Err("Use distinct, printable choices and recommend only a listed choice.");
            }
            questions.push(q);
        }
        Ok(questions)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn group_and_defaults() {
        let group=Question::parse(&json!({"questions":[{"question":"Continue?","confirmation":true},{"question":"Which?","options":["a","b"],"recommended":"b","is_multi_select":true},{"question":"Why?"}]})).unwrap();
        assert_eq!(group[0].options, ["No", "Yes"]);
        assert!(group[1].is_multi_select);
        assert!(group[2].options.is_empty());
    }
    #[test]
    fn provider_group_preface_is_context_and_preserves_choices() {
        let group = Question::parse(&json!({
            "question":"Choose a study plan.",
            "questions":[
                {"question":"Which format?", "options":["Text","Chart","Quiz","Map"]},
                {"question":"How long?", "options":["Short","Medium","Long"]}
            ]
        }))
        .unwrap();
        assert_eq!(group.len(), 2);
        assert_eq!(group[0].description, "Choose a study plan.");
        assert_eq!(group[0].options.len(), 4);
        assert!(group[1].description.is_empty());
        assert_eq!(group[1].options.len(), 3);
        let mixed = Question::parse(&json!({"questions":["What topic?",{
            "prompt":"Select formats", "multiSelect":true,"recommendedOption":"Notes",
            "choices":[{"label":"Notes","description":"For review"},{"text":"Quiz"}]
        }]}))
        .unwrap();
        assert_eq!(mixed[0].question, "What topic?");
        assert_eq!(mixed[1].options, ["Notes", "Quiz"]);
        assert!(mixed[1].is_multi_select);
        assert!(mixed[1].description.contains("For review"));
    }

    #[test]
    fn reject_bad_requests() {
        for input in [
            json!({"questions":[]}),
            json!({"question":"\u{001b}", "questions":["Q"]}),
            json!({"question":"Intro","questions":vec!["Q";7]}),
            json!({"question":"Intro","options":["A"],"questions":["Q"]}),
            json!({"question":"Q","choices":[{"label":"Skip"}]}),
            json!({"question":"Q","choices":[{"label":"A"},"A"]}),
            json!({"question":"\u{001b}"}),
            json!({"question":"Q","options":["Skip"]}),
            json!({"question":"Q","recommended":"missing"}),
            json!({"question":"Q","confirmation":true,"options":["yes"]}),
        ] {
            assert!(Question::parse(&input).is_err())
        }
    }
}
