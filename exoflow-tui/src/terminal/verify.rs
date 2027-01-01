//! Project verification runner with real exit-code handling and bounded output.

use std::{path::Path, time::Duration};

use serde::Serialize;
use tokio::{
    io::{AsyncRead, AsyncReadExt},
    process::{Child, Command},
    time::timeout,
};

const MAX_OUTPUT_BYTES: usize = 48 * 1024;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_TYPECHECK_LINT_ATTEMPTS: usize = 3;

#[derive(Debug, Clone, Serialize)]
pub struct VerifyStep {
    pub name: String,
    pub passed: bool,
    pub output: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct VerifyResult {
    pub passed: bool,
    pub steps: Vec<VerifyStep>,
    pub blocked: bool,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyCommand {
    pub name: &'static str,
    pub program: &'static str,
    pub args: &'static [&'static str],
}

pub fn commands_for_project(cwd: &Path) -> Vec<VerifyCommand> {
    let mut commands = Vec::new();
    if cwd.join("tsconfig.json").is_file() {
        commands.push(VerifyCommand {
            name: "tsc",
            program: "npx",
            args: &["--no-install", "tsc", "--noEmit"],
        });
    }
    if [
        ".eslintrc",
        ".eslintrc.json",
        ".eslintrc.js",
        ".eslintrc.cjs",
        ".eslintrc.yaml",
        ".eslintrc.yml",
        "eslint.config.js",
        "eslint.config.mjs",
        "eslint.config.cjs",
    ]
    .iter()
    .any(|name| cwd.join(name).is_file())
    {
        commands.push(VerifyCommand {
            name: "eslint",
            program: "npx",
            args: &["--no-install", "eslint", "--quiet", "."],
        });
    }
    if cwd.join("package.json").is_file() {
        commands.push(VerifyCommand {
            name: "npm test",
            program: "npm",
            args: &["test"],
        });
    }
    commands
}

fn attempts_for(name: &str) -> usize {
    if name == "npm test" {
        1
    } else {
        MAX_TYPECHECK_LINT_ATTEMPTS
    }
}

pub async fn run_verification(cwd: &Path) -> VerifyResult {
    let commands = commands_for_project(cwd);
    let mut steps = Vec::new();
    let mut blocked = false;
    for command in commands {
        let attempts = attempts_for(command.name);
        let mut command_passed = false;
        for attempt in 1..=attempts {
            let (passed, output) = run_command(cwd, command.program, command.args).await;
            steps.push(VerifyStep {
                name: if attempts == 1 {
                    command.name.to_owned()
                } else {
                    format!("{} (attempt {attempt})", command.name)
                },
                passed,
                output,
            });
            if passed {
                command_passed = true;
                break;
            }
        }
        blocked |= !command_passed;
    }
    VerifyResult {
        passed: !steps.is_empty() && steps.iter().all(|step| step.passed),
        steps,
        blocked,
    }
}

async fn run_command(cwd: &Path, program: &str, args: &[&str]) -> (bool, String) {
    let mut command = Command::new(program);
    exoflow_sdk::tools::protect_environment(&mut command);
    let spawn = command
        .args(args)
        .current_dir(cwd)
        .kill_on_drop(true)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn();
    let mut child = match spawn {
        Ok(child) => child,
        Err(error) => return (false, format!("Could not start {program}: {error}")),
    };
    collect_output(&mut child).await
}

async fn collect_output(child: &mut Child) -> (bool, String) {
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let stdout_task = tokio::spawn(async move { read_capped(stdout).await });
    let stderr_task = tokio::spawn(async move { read_capped(stderr).await });
    let status = timeout(COMMAND_TIMEOUT, child.wait()).await;
    let status = match status {
        Ok(Ok(status)) => status,
        Ok(Err(error)) => return (false, format!("Failed waiting for process: {error}")),
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return (
                false,
                format!(
                    "Verification command timed out after {} seconds",
                    COMMAND_TIMEOUT.as_secs()
                ),
            );
        }
    };
    let out = stdout_task.await.unwrap_or_default();
    let err = stderr_task.await.unwrap_or_default();
    let mut output = String::new();
    if !out.is_empty() {
        output.push_str(&out);
    }
    if !err.is_empty() {
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str(&err);
    }
    let output = output.trim().to_owned();
    let output = if output.is_empty() {
        "(no output)".to_owned()
    } else {
        output
    };
    (status.success(), output)
}

async fn read_capped<R: AsyncRead + Unpin>(mut pipe: Option<R>) -> String {
    let Some(mut pipe) = pipe.take() else {
        return String::new();
    };
    let mut stored = Vec::new();
    let mut buffer = [0; 4096];
    let mut truncated = false;
    loop {
        match pipe.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(count) => {
                let remaining = MAX_OUTPUT_BYTES.saturating_sub(stored.len());
                let keep = count.min(remaining);
                stored.extend_from_slice(&buffer[..keep]);
                truncated |= keep < count;
            }
        }
    }
    let mut text = String::from_utf8_lossy(&stored).into_owned();
    if truncated {
        text.push_str("\n… verification output truncated");
    }
    text
}

pub fn format_result(result: &VerifyResult) -> String {
    let mut lines = vec!["--- Verification ---".to_owned()];
    if result.steps.is_empty() {
        lines.push("No recognized TypeScript, ESLint, or npm test checks were found.".into());
    }
    for step in &result.steps {
        lines.push(format!(
            "[{}] {}",
            if step.passed { "✓" } else { "✗" },
            step.name
        ));
        if !step.passed && step.output != "(no output)" {
            lines.push(format!(
                "  {}",
                step.output.chars().take(500).collect::<String>()
            ));
        }
    }
    if result.blocked {
        lines.push("\n[STATUS: BLOCKED]".into());
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn discovers_only_project_applicable_checks() {
        let root = std::env::temp_dir().join(format!("exoflow-verify-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("tsconfig.json"), "{}").unwrap();
        fs::write(root.join("package.json"), "{}").unwrap();
        fs::write(root.join("eslint.config.js"), "export default []").unwrap();
        let names = commands_for_project(&root)
            .into_iter()
            .map(|cmd| cmd.name)
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["tsc", "eslint", "npm test"]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn formatter_reports_exit_failure_as_blocked() {
        let result = VerifyResult {
            passed: false,
            blocked: true,
            steps: vec![VerifyStep {
                name: "tsc".into(),
                passed: false,
                output: "Type error".into(),
            }],
        };
        let formatted = format_result(&result);
        assert!(formatted.contains("[✗] tsc"));
        assert!(formatted.contains("STATUS: BLOCKED"));
    }

    #[test]
    fn retries_typecheck_and_lint_but_runs_npm_tests_once() {
        assert_eq!(attempts_for("tsc"), 3);
        assert_eq!(attempts_for("eslint"), 3);
        assert_eq!(attempts_for("npm test"), 1);
    }
}
