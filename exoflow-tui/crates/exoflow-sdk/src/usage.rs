//! One meter per request. Final usage is cumulative, including on split streams.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Usage {
    pub total: u64,
    pub estimated: bool,
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cached: Option<u64>,
    pub reasoning: Option<u64>,
    pub tool_estimate: u64,
}

impl Usage {
    pub fn accumulate(&mut self, next: Self) {
        if self.total == 0 {
            *self = next;
            return;
        }
        self.total = self.total.saturating_add(next.total);
        self.estimated |= next.estimated;
        self.tool_estimate = self.tool_estimate.saturating_add(next.tool_estimate);
        for (current, added) in [
            (&mut self.input, next.input),
            (&mut self.output, next.output),
            (&mut self.cached, next.cached),
            (&mut self.reasoning, next.reasoning),
        ] {
            *current = current.zip(added).map(|(x, y)| x.saturating_add(y));
        }
    }
    pub fn label(&self) -> String {
        format!("{}{}", if self.estimated { "~" } else { "" }, self.total)
    }
}

struct Count(u64);
impl std::io::Write for Count {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 = self.0.saturating_add(buf.len() as u64);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
pub fn json_bytes(value: &(impl Serialize + ?Sized)) -> u64 {
    let mut count = Count(0);
    let _ = serde_json::to_writer(&mut count, value);
    count.0
}

#[derive(Default)]
pub struct Meter {
    wire: Value,
    input_bytes: u64,
    output_bytes: u64,
    tool_bytes: u64,
}
impl Meter {
    pub fn new(system: &str, history: &[Value], tools: &[Value]) -> Self {
        let schemas = if tools.is_empty() {
            0
        } else {
            json_bytes(tools)
        };
        let mut meter = Self {
            input_bytes: system.len() as u64 + schemas,
            tool_bytes: schemas,
            ..Self::default()
        };
        for message in history {
            let n = json_bytes(message);
            meter.input_bytes += n;
            if message["role"] == "tool" {
                meter.tool_bytes += n
            } else if let Some(calls) = message.get("tool_calls") {
                meter.tool_bytes += json_bytes(calls)
            }
        }
        meter
    }
    pub fn observe(&mut self, event: &Value) {
        if event["type"] == "context_reduced"
            && let Some(bytes) = event["input_bytes"].as_u64()
        {
            self.input_bytes = bytes;
            self.tool_bytes = self.tool_bytes.min(bytes);
        }
        if let Some(obj) = event["usage"].as_object() {
            for (key, value) in obj {
                if !value.is_null() {
                    self.wire[key] = value.clone()
                }
            }
        }
        for key in ["text", "partial_json"] {
            if let Some(delta) = event["delta"][key].as_str() {
                self.output_bytes += delta.len() as u64;
                if key == "partial_json" {
                    self.tool_bytes += delta.len() as u64
                }
            }
        }
    }
    pub fn finish(self) -> Usage {
        let v = &self.wire;
        let number = |p: &str| v.pointer(p).and_then(Value::as_u64);
        let read = number("/cache_read_input_tokens");
        let input = number("/prompt_tokens").or_else(|| {
            number("/input_tokens").map(|n| {
                n.saturating_add(read.unwrap_or(0))
                    .saturating_add(number("/cache_creation_input_tokens").unwrap_or(0))
            })
        });
        let output = number("/completion_tokens").or_else(|| number("/output_tokens"));
        let total =
            number("/total_tokens").or_else(|| input.zip(output).map(|(x, y)| x.saturating_add(y)));
        let estimated = total.is_none();
        let input = input.or_else(|| estimated.then(|| self.input_bytes.div_ceil(4)));
        let output = output.or_else(|| estimated.then(|| self.output_bytes.div_ceil(4)));
        Usage {
            total: total.unwrap_or_else(|| input.unwrap_or(0).saturating_add(output.unwrap_or(0))),
            estimated,
            input,
            output,
            cached: read
                .or_else(|| number("/prompt_tokens_details/cached_tokens"))
                .or_else(|| number("/input_tokens_details/cached_tokens")),
            reasoning: number("/completion_tokens_details/reasoning_tokens")
                .or_else(|| number("/output_tokens_details/reasoning_tokens")),
            tool_estimate: self.tool_bytes.div_ceil(4),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn split_anthropic_usage_and_repeated_frames() {
        let mut meter = Meter::default();
        meter.observe(&json!({"usage":{"input_tokens":3,"cache_read_input_tokens":6,"cache_creation_input_tokens":4,"output_tokens":1}}));
        for _ in 0..2 {
            meter.observe(&json!({"usage":{"output_tokens":7}}));
        }
        let u = meter.finish();
        assert_eq!(
            (u.input, u.output, u.total, u.cached),
            (Some(13), Some(7), 20, Some(6))
        );
    }
    #[test]
    fn subsets_are_not_billed_twice() {
        for data in [
            json!({"prompt_tokens":17,"completion_tokens":3,"prompt_tokens_details":{"cached_tokens":13},"completion_tokens_details":{"reasoning_tokens":2}}),
            json!({"input_tokens":17,"output_tokens":3,"input_tokens_details":{"cached_tokens":13},"output_tokens_details":{"reasoning_tokens":2},"total_tokens":20}),
        ] {
            let mut meter = Meter::default();
            meter.observe(&json!({"usage":data}));
            let u = meter.finish();
            assert_eq!(
                (u.total, u.reasoning, u.cached, u.estimated),
                (20, Some(2), Some(13), false)
            );
        }
    }
    #[test]
    fn incomplete_counts_are_visible() {
        let mut u = Meter::new("abcd", &[], &[]).finish();
        assert_eq!(u.label(), "~1");
        u.accumulate(Usage {
            total: 10,
            ..Default::default()
        });
        assert_eq!(u.label(), "~11");
        assert!(u.input.is_none());
    }
}
