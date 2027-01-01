//! Bounded recovery for a model that announces work without requesting a tool.
//! This policy can request another provider response. It never constructs or
//! executes a tool call, and cannot grant access.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Answer,
    Retry(&'static str),
    Incomplete(&'static str),
}
pub const TOOL_GUIDANCE: &str = "For a request to inspect or change local data, call the appropriate available tool in this response. A promise to inspect is not a tool call. Use tree-exocore for a directory, then read-exocore for relevant files. For implementation requests use create-exocore for new files and edit-exocore for changes. Use only the listed tools. Never print tool requests in chat. After each result, continue remaining work with the next necessary tool. Finish with a concise answer once the request is satisfied. If blocked, say what prevented progress and stop. Never repeat a denied action, invent evidence, or use a shell to bypass access rules. Answer ordinary conversation and requests for advice directly.";

const REPAIR: &str = "Your previous response announced work or omitted a usable tool request. Take the next necessary action now using the registered tool protocol. If you have sufficient evidence, answer with the result. If the action cannot be performed, state the specific blocker and stop. Do not repeat your plan.";
const STALLED: &str =
    "Stopped because the model returned no usable next action. The task remains unverified.";
#[derive(Default)]
pub struct Progress {
    pending_retry: bool,
    repairs: u8,
    pub attempted: bool,
    pub denied: bool,
}
impl Progress {
    pub fn called(&mut self) {
        self.attempted = true;
        self.pending_retry = false;
    }

    /// Classify only replies without a tool call. The caller separately
    /// enforces cancellation, provider errors and its request budget.
    pub fn reply(&mut self, response: &str, requires_evidence: bool, more_steps: bool) -> Outcome {
        let reply = response.trim();
        let lower = reply
            .chars()
            .take(800)
            .collect::<String>()
            .to_lowercase()
            .replace('’', "'");
        let question = reply.ends_with('?') || reply.ends_with('？');
        let blocked = reports_blocker(&lower);
        let opening = lower.trim_start_matches([' ', '\n', '*', '-', '>']);
        let preface =
            opening.split_once(". ").map_or(
                opening,
                |(first, rest)| if first.len() < 30 { rest } else { opening },
            );
        let intent = |s: &str| {
            [
                "i'll ",
                "i will ",
                "i'm going to ",
                "let me ",
                "next i'll ",
                "next, i'll ",
                "i am going to ",
                "first, i'll ",
                "sisimulan ko ",
                "titingnan ko ",
                "babasahin ko ",
                "susuriin ko ",
                "i-check ko ",
                "iinspect ko ",
            ]
            .iter()
            .any(|prefix| s.starts_with(prefix))
        };
        let announce = (intent(opening) || intent(preface))
            && ![
                "let me know",
                "i'll call you",
                "i'll remember",
                "i'll keep that in mind",
                "i'll be here",
                "i'll use that name",
            ]
            .iter()
            .any(|s| opening.starts_with(s))
            && reply.len() <= 750
            && !reply.contains("\n\n")
            && !reply.contains("```");
        let malformed = [
            "{\"tools\"",
            "{\"tool_calls\"",
            "<tool_call ",
            "<tool_call>",
            "<continue>",
        ]
        .iter()
        .any(|marker| opening.starts_with(marker));
        if blocked || question || self.denied {
            return if reply.is_empty() || malformed || (announce && !blocked && !question) {
                Outcome::Incomplete(STALLED)
            } else {
                Outcome::Answer
            };
        }
        if !(reply.is_empty() || malformed || announce || requires_evidence && !self.attempted) {
            return Outcome::Answer;
        }
        if more_steps && !self.pending_retry && self.repairs < 3 {
            self.pending_retry = true;
            self.repairs += 1;
            Outcome::Retry(REPAIR)
        } else {
            Outcome::Incomplete(STALLED)
        }
    }
}

/// Some chat models restart a conversation after a large tool result.
/// Keep genuine findings, specific questions and permission blockers intact.
pub fn greeting_reset(reply: &str) -> bool {
    let reply = reply.trim();
    if reply.is_empty()
        || reply.len() > 420
        || reply.contains(['\n', '`'])
        || reports_blocker(reply)
    {
        return false;
    }
    let lower = reply.to_lowercase();
    let greeting = lower
        .split(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or("");
    if !matches!(greeting, "hello" | "hi" | "hey" | "kumusta" | "kamusta") {
        return false;
    }
    lower.trim_end_matches(['!', '.', '?']) == greeting
        || [
            "how can i help",
            "how can i assist",
            "what can i do for you",
            "what would you like me to do",
            "what do you need help with",
            "paano kita matutulungan",
        ]
        .iter()
        .any(|s| lower.find(s).is_some_and(|at| at <= 48))
}

/// Identify a direct report of a blocker without treating a file containing
/// the word "blocked" as a failed worker assignment.
pub fn reports_blocker(reply: &str) -> bool {
    let lower = reply
        .trim_start()
        .chars()
        .take(512)
        .collect::<String>()
        .to_lowercase()
        .replace('’', "'");
    lower.starts_with("blocked")
        || [
            "i cannot ",
            "i can't ",
            "i was unable to ",
            "i'm unable to ",
            "unable to proceed",
            "permission denied",
            "access denied",
            "outside the workspace",
            "outside your workspace",
            "outside my workspace",
            "outside the current workspace",
            "i need access",
            "i need permission",
            "please provide",
            "please share",
            "hindi ko ma",
            "walang access",
            "kailangan ko ng",
        ]
        .iter()
        .any(|s| lower.contains(s))
}

/// Explicit local inspection requests need evidence even if the model omits
/// a preamble. Avoid interpreting questions about how to use a tool as orders.
pub fn inspection_requested(request: &str) -> bool {
    let lower = request.to_lowercase();
    let text = lower.trim();
    if [
        "how ",
        "what is ",
        "explain how",
        "paano ",
        "plan ",
        "just explain",
        "write a plan",
    ]
    .iter()
    .any(|p| text.starts_with(p))
        || [
            "don't use tools",
            "no tools",
            "without tools",
            "do not use tools",
            "plan only",
            "wag gumamit",
        ]
        .iter()
        .any(|p| text.contains(p))
    {
        return false;
    }
    let words = text
        .split(|c: char| !c.is_alphanumeric())
        .collect::<Vec<_>>();
    let action = words.iter().any(|w| {
        matches!(
            *w,
            "inspect" | "read" | "scan" | "list" | "review" | "basahin" | "tingnan" | "suriin"
        )
    });
    let local = text.contains('/')
        || text.contains('#')
        || words.iter().any(|w| {
            matches!(
                *w,
                "files"
                    | "file"
                    | "folder"
                    | "directory"
                    | "workspace"
                    | "project"
                    | "repo"
                    | "repository"
                    | "codebase"
            )
        });
    action && local
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preamble_is_not_a_result_and_repairs_are_bounded() {
        let mut p = Progress::default();
        let promise = "I'll start by exploring the directory structure to understand what we're working with.";
        assert!(matches!(p.reply(promise, true, true), Outcome::Retry(_)));
        assert!(matches!(
            p.reply(promise, true, true),
            Outcome::Incomplete(_)
        ));
        p.called();
        assert!(matches!(
            p.reply("Next, I’ll read the source.", true, true),
            Outcome::Retry(_)
        ));
        p.called();
        assert_eq!(
            p.reply("Read both files. The entry point is main.rs.", true, true),
            Outcome::Answer
        );
        assert!(matches!(
            p.reply("Titingnan ko ang folder.", true, false),
            Outcome::Incomplete(_)
        ));
    }
    #[test]
    fn normal_conversation_questions_and_blockers_stop() {
        for text in [
            "Hello!",
            "I cannot access that folder.",
            "Which branch?",
            "Hindi ko mabuksan ang folder.",
        ] {
            assert_eq!(
                Progress::default().reply(text, text != "Hello!", true),
                Outcome::Answer
            );
        }
        assert_eq!(
            Progress::default().reply("Let me know if you need anything else.", false, true),
            Outcome::Answer
        );
        assert!(inspection_requested("/tmp/project can you read all"));
        assert!(inspection_requested("paki read #src/"));
        assert!(!inspection_requested("How do I read files in Rust?"));
        assert!(!inspection_requested("describe this code without tools"));
        let mut p = Progress {
            denied: true,
            ..Default::default()
        };
        assert!(matches!(
            p.reply("I will try again.", true, true),
            Outcome::Incomplete(_)
        ));
    }
}
/// Recognize only a complete instruction to read the whole current project.
/// Extra clauses, quoted examples and ambiguous objects must stay model-driven.
pub fn current_workspace_request(request: &str) -> bool {
    if request.len() > 160 {
        return false;
    }
    let lower = request.to_ascii_lowercase();
    let words = lower
        .split_whitespace()
        .map(|word| word.trim_end_matches(['?', '!', '.', ',']))
        .collect::<Vec<_>>();
    // A greeting and polite qualifiers are harmless only when the rest
    // of the request is a complete, unambiguous workspace instruction.
    let words = match words.as_slice() {
        ["hi" | "hello" | "hey", rest @ ..] => rest,
        other => other,
    };
    let words = match words {
        ["can" | "could" | "would", "you", rest @ ..] => rest,
        other => other,
    };
    let words = words.strip_prefix(&["please"]).unwrap_or(words);
    let words = words.strip_prefix(&["paki"]).unwrap_or(words);
    let ["read" | "basahin" | "pakibasa" | "basa", rest @ ..] = words else {
        return false;
    };
    let rest = rest.strip_suffix(&["please"]).unwrap_or(rest);
    let rest = rest.strip_prefix(&["mo"]).unwrap_or(rest);
    let rest = rest.strip_prefix(&["ang"]).unwrap_or(rest);
    let subject = match rest {
        ["the" | "this" | "current", tail @ ..] => tail,
        other => other,
    };
    if matches!(
        subject,
        [
            "whole" | "entire" | "buong",
            "project" | "workspace" | "repo" | "repository" | "codebase" | "folder" | "directory"
        ] | ["buong", "project" | "folder", "na", "ito"]
    ) {
        return true;
    }
    let ["all" | "everything" | "lahat", rest @ ..] = rest else {
        return false;
    };
    let rest = match rest {
        ["files", rest @ ..] | ["ng", "files", rest @ ..] => rest,
        other => other,
    };
    matches!(
        rest,
        [] | ["here" | "dito"]
            | [
                "in",
                "this" | "current",
                "workspace" | "project" | "directory" | "folder"
            ]
            | ["sa", "folder" | "project" | "workspace", "na", "ito"]
    )
}

/// An unqualified whole-workspace read resolves to "." in the caller's
/// approved workspace. All other instructions require one explicit target.
pub fn direct_folder_request(request: &str) -> Option<&str> {
    if current_workspace_request(request) {
        return Some(".");
    }
    let mut rest = request.trim();
    let mut target = None;
    let mut verb = false;
    while !rest.is_empty() {
        let tagged = rest.starts_with('#');
        let input = rest.strip_prefix('#').unwrap_or(rest);
        let (token, tail) = match input.chars().next()? {
            quote @ ('"' | '\'') => input[1..].split_once(quote)?,
            _ => input.split_once(char::is_whitespace).unwrap_or((input, "")),
        };
        rest = tail.trim_start();
        if token.chars().any(char::is_control) || token.is_empty() {
            return None;
        }
        if tagged
            || std::path::Path::new(token).is_absolute()
            || token.starts_with("./")
            || token == "."
        {
            if target.replace(token).is_some()
                || token.starts_with("//")
                || token.starts_with(r"\\")
            {
                return None;
            }
            continue;
        }
        let word = token
            .trim_matches(['.', ',', '?', '!', ':'])
            .to_ascii_lowercase();
        match word.as_str() {
            "read" | "basahin" | "pakibasa" | "basa" | "inspect" | "suriin" => verb = true,
            "" | "can" | "could" | "would" | "you" | "please" | "all" | "everything" | "the"
            | "in" | "this" | "folder" | "directory" | "files" | "of" | "paki" | "lahat"
            | "ang" | "sa" | "mo" | "ng" | "yung" | "ito" | "na" | "mga" => (),
            _ => return None,
        }
    }
    target.filter(|_| verb)
}

#[cfg(test)]
mod direct_tests {
    use super::direct_folder_request as parse;
    #[test]
    fn whole_workspace_requires_a_complete_read_instruction() {
        for prompt in [
            "can you read all",
            "hi read whole project",
            "Hello, could you please read the entire repository?",
            "read this whole workspace",
            "paki basahin mo ang buong project",
            "READ ALL!",
            "Could you please read all files in this folder?",
            "read everything here",
            "paki read lahat",
            "basahin mo ang lahat ng files dito",
            "pakibasa lahat sa project na ito",
        ] {
            assert_eq!(parse(prompt), Some("."), "{prompt}");
        }
        for prompt in [
            "can you read",
            "read all this",
            "can you read all the messages",
            "read all ..",
            "read all except src",
            "hi read whole project except tests",
            "read the entire folder /tmp",
            "do not read the whole project",
            "read my whole project and edit it",
            "hi read whole project without tools",
            "what does read whole project mean?",
            "do not read all files",
            "huwag basahin lahat",
            "what does 'read all' mean?",
            "can you read all without tools",
            "read all and edit README",
            "read all; run tests",
            "read all\nrm -rf project",
            "read \"all\"",
            "read all https://example.org",
        ] {
            assert_eq!(parse(prompt), None, "{prompt}");
        }
    }

    #[test]
    fn only_clear_direct_requests_are_eligible() {
        assert_eq!(
            parse("/tmp/skills-main can you read all?"),
            Some("/tmp/skills-main")
        );
        assert_eq!(parse("paki read lahat #\"two words/\""), Some("two words/"));
        assert_eq!(parse("Basahin mo ang #src/"), Some("src/"));
        for input in [
            "do not read #src",
            "explain how to read #src",
            "read #one #two",
            "read #a without tools",
            "don't inspect /tmp/project",
            "read https://example.org",
        ] {
            assert_eq!(parse(input), None, "{input}");
        }
    }
}
