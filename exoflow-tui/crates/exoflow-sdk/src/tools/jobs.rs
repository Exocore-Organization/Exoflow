//! Actions handled by the terminal's session manager. No detached SDK processes.
use super::{Result, SdkError, ToolDefinition, Value, json};

#[derive(Debug, serde::Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum JobAction {
    Start { command: String },
    List {},
    Output { id: u64 },
    Stop { id: u64 },
}

impl JobAction {
    pub fn definition() -> ToolDefinition {
        ToolDefinition {
            name: "cshell".into(),
            description: "Manage this chat's background jobs in /cshell. start requires a foreground command (no trailing &). list shows jobs. output and stop require the returned job id, never a PID. Check status and verify readiness separately.".into(),
            input_schema: json!({"type":"object","additionalProperties":false,"properties":{
                "action":{"type":"string","enum":["start","list","output","stop"]},
                "command":{"type":"string","description":"Single line, required for start only"},
                "id":{"type":"integer","minimum":1,"description":"Job number for output or stop only"}
            },"required":["action"]}),
        }
    }

    pub fn parse(input: &Value) -> Result<Self> {
        if !super::supports_shell() {
            return Err(SdkError::new(
                "Shell execution is unavailable in the native Android app.",
            ));
        }
        let request: Self = serde_json::from_value(input.clone()).map_err(|_| {
            SdkError::new(
                "Use start with command, list alone, or output/stop with a positive job id.",
            )
        })?;
        match &request {
            Self::Start { command }
                if command.trim().is_empty()
                    || command.len() > 4096
                    || command.chars().any(char::is_control) =>
            {
                Err(SdkError::new(
                    "Use a single command line of at most 4096 bytes.",
                ))
            }
            Self::Output { id: 0 } | Self::Stop { id: 0 } => {
                Err(SdkError::new("Job IDs start at 1."))
            }
            _ => Ok(request),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn job_arguments_are_exclusive_and_typed() {
        let def = JobAction::definition();
        assert_eq!(def.to_api_format()["function"]["name"], "cshell-exocore");
        for v in [
            json!({"action":"start","command":"npm start"}),
            json!({"action":"list"}),
            json!({"action":"output","id":2}),
            json!({"action":"stop","id":1}),
        ] {
            super::super::validate(&def, &v).unwrap();
        }
        for v in [
            json!({"action":"start","command":"a\nb"}),
            json!({"action":"start","command":"  "}),
            json!({"action":"list","command":"pwd"}),
            json!({"action":"stop","pid":1}),
            json!({"action":"output","id":0}),
            json!({"action":"stop","id":"1"}),
            json!({"action":"kill","id":1}),
        ] {
            assert!(super::super::validate(&def, &v).is_err());
        }
    }
}
