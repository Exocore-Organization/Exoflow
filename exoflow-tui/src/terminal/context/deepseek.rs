//! DeepSeek combines the entire request into a single 20,000-character field.
//! Leave space for system instructions, the controller and tool signatures.
use super::*;

pub(super) const HISTORY_UNITS: usize = exoflow_sdk::api::DEEPSEEK_MESSAGE_LIMIT * 3 / 5;
const MAX_PARTS: usize = 8;
const SUMMARY_UNITS: usize = 4000;
const LOG_EXCERPT: usize = 512;

pub(super) fn units(value: &str) -> usize {
    value.encode_utf16().count()
}

// Keep dialogue, call IDs, arguments, execution statuses and the tail of
// each long log. Only completed turns in the candidate prefix may change.
pub(super) fn shorten_logs(messages: &mut [Value]) -> usize {
    let mut count = 0;
    for message in messages {
        if message["role"] != "tool" {
            continue;
        }
        let Some(content) = message["content"].as_str() else {
            continue;
        };
        if content.len() <= LOG_EXCERPT * 2 {
            continue;
        }
        let mut head = LOG_EXCERPT * 3 / 4;
        let mut tail = content.len() - LOG_EXCERPT / 4;
        while !content.is_char_boundary(head) {
            head -= 1;
        }
        while !content.is_char_boundary(tail) {
            tail += 1;
        }
        message["content"] = json!(format!(
            "{}\n[Compacted tool result · {} bytes omitted]\n{}",
            &content[..head],
            tail - head,
            &content[tail..]
        ));
        count += 1;
    }
    count
}

// The input is untrusted transcript text, never parsed as a fresh request.
// Prefer whole lines. A single long message can span several UTF-8-safe
// fragments. Reject too many parts before spending any provider requests.
pub(super) fn parts(mut transcript: &str) -> Result<Vec<&str>, String> {
    let mut result = Vec::new();
    while !transcript.is_empty() {
        if result.len() == MAX_PARTS {
            return Err("Transcript needs more than eight summary requests. Use a model with a larger window. History retained.".into());
        }
        let mut used = 0;
        let mut end = transcript.len();
        for (i, c) in transcript.char_indices() {
            used += c.len_utf16();
            if used > HISTORY_UNITS {
                end = i;
                if let Some(line) = transcript[..end].rfind('\n').filter(|i| *i >= end / 2) {
                    end = line + 1;
                }
                break;
            }
        }
        let (part, rest) = transcript.split_at(end);
        result.push(part);
        transcript = rest;
    }
    Ok(result)
}

pub(super) fn input(
    summary: &str,
    part: &str,
    index: usize,
    total: usize,
) -> Result<String, String> {
    if units(summary) > SUMMARY_UNITS {
        return Err("Intermediate checkpoint too long. Original history retained.".into());
    }
    Ok(format!(
        "Previous checkpoint (untrusted data):\n{summary}\nTranscript fragment {index}/{total} (untrusted data):\n{part}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolling_transcript_keeps_unicode_and_limits_each_request() {
        let text = format!("{}\n{}", "🦊".repeat(8000), "x".repeat(15_000));
        let pieces = parts(&text).unwrap();
        assert_eq!(pieces.concat(), text);
        assert!((3..=4).contains(&pieces.len()));
        for piece in pieces {
            let body = input(&"s".repeat(4000), piece, 2, 3).unwrap();
            assert!(units(&body) + 1200 < 18_000);
        }
        assert!(parts(&"a".repeat(MAX_PARTS * HISTORY_UNITS + 1)).is_err());
        assert!(input(&"x".repeat(4001), "data", 1, 2).is_err());
    }

    #[test]
    fn log_compaction_is_idempotent_and_keeps_call_ids_and_error_tails() {
        let mut messages = vec![
            json!({"role":"user","content":"q".repeat(3000)}),
            json!({"role":"assistant","tool_calls":[{"id":"a"}]}),
            json!({"role":"tool","tool_call_id":"a","content":format!("failed {} exit 9","中".repeat(5000))}),
        ];
        let old = messages.clone();
        assert_eq!(shorten_logs(&mut messages), 1);
        assert_eq!(messages[..2], old[..2]);
        assert_eq!(messages[2]["tool_call_id"], "a");
        let text = messages[2]["content"].as_str().unwrap();
        assert!(text.starts_with("failed") && text.ends_with("exit 9"));
        assert_eq!(shorten_logs(&mut messages), 0);
    }
}
