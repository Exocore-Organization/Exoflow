use std::{path::PathBuf, process::Stdio, time::Instant};

use super::{Status, ToolContext, ToolReport};
use crate::error::{Result, SdkError};
use serde_json::Value;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::Command,
    sync::{Mutex, mpsc},
    task::JoinHandle,
    time::{Duration, sleep},
};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_SHELL_CAPTURE: usize = 1024 * 1024;

/// Keep the user toolchain and locale, but never pass provider credentials or
/// automatic shell initialization scripts to subprocesses. This is not a sandbox.
pub fn protect_environment(command: &mut Command) {
    for (name, _) in std::env::vars_os() {
        if protected_variable(&name.to_string_lossy()) {
            command.env_remove(name);
        }
    }
}
fn protected_variable(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "BASH_ENV"
            | "ENV"
            | "SSH_AUTH_SOCK"
            | "SSH_AGENT_PID"
            | "GIT_ASKPASS"
            | "SSH_ASKPASS"
            | "GITHUB_PAT"
            | "GH_TOKEN"
    ) || upper.starts_with("EXOFLOW_")
        || upper.starts_with("EXOCODE_")
        || [
            "_API_KEY",
            "_APIKEY",
            "_SECRET",
            "_TOKEN",
            "_PASSWORD",
            "_PRIVATE_KEY",
            "_ACCESS_KEY_ID",
            "_SECRET_ACCESS_KEY",
            "_CREDENTIALS",
        ]
        .iter()
        .any(|suffix| upper.ends_with(suffix))
}

pub(super) async fn run(input: Value, context: Option<&mut ToolContext>) -> Result<ToolReport> {
    if !super::supports_shell() {
        return Err(SdkError::new(
            "Shell execution is unavailable in the native Android app.",
        ));
    }
    let command_text = input
        .get("command")
        .and_then(Value::as_str)
        .ok_or_else(|| SdkError::new("command is required"))?;
    let ctx = context
        .filter(|c| c.allow_shell)
        .ok_or_else(|| SdkError::new("Shell requires explicit approval"))?;
    let base = ctx.cwd.clone().unwrap_or(std::env::current_dir()?);
    let cwd = super::workspace_path(&base, &PathBuf::from(input["cwd"].as_str().unwrap_or(".")))?;
    let timeout_ms = input
        .get("timeout")
        .and_then(Value::as_u64)
        .map(Duration::from_millis)
        .unwrap_or(DEFAULT_TIMEOUT)
        .min(ctx.timeout.unwrap_or(Duration::from_secs(600)))
        .min(Duration::from_secs(if ctx.shell_pid.is_some() {
            86400
        } else {
            600
        }));
    let max_capture = ctx
        .max_output_bytes
        .unwrap_or(MAX_SHELL_CAPTURE)
        .clamp(1024, MAX_SHELL_CAPTURE);
    let cancellation = ctx.cancellation.clone();
    let output_sender = ctx.shell_output.clone();
    let input_receiver = ctx.shell_input.take();

    #[cfg(unix)]
    let mut process = Command::new("bash");
    #[cfg(unix)]
    process.process_group(0).arg("-c");
    #[cfg(windows)]
    let mut process = Command::new("cmd.exe");
    #[cfg(windows)]
    process.args(["/D", "/S", "/C"]);
    process
        .arg(command_text)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    protect_environment(&mut process);
    process.current_dir(cwd);
    let started = Instant::now();
    let mut child = process
        .spawn()
        .map_err(|error| SdkError::new(format!("could not start shell: {error}")))?;
    if let (Some(pid), Some(id)) = (&ctx.shell_pid, child.id()) {
        pid.store(id, std::sync::atomic::Ordering::Release);
    }
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| SdkError::new("shell stdout unavailable"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| SdkError::new("shell stderr unavailable"))?;
    let stdout_task = tokio::spawn(capture_output(
        stdout,
        max_capture / 2,
        output_sender.clone(),
        ctx.shell_pid.is_some(),
    ));
    let stderr_task = tokio::spawn(capture_output(
        stderr,
        max_capture - max_capture / 2,
        output_sender,
        ctx.shell_pid.is_some(),
    ));
    let input_task = child
        .stdin
        .take()
        .map(|stdin| tokio::spawn(forward_input(stdin, input_receiver)));

    enum WaitOutcome {
        Exited(std::io::Result<std::process::ExitStatus>),
        Cancelled,
        TimedOut,
    }
    let outcome = tokio::select! {
        status = child.wait() => WaitOutcome::Exited(status),
        _ = cancellation.cancelled() => WaitOutcome::Cancelled,
        _ = sleep(timeout_ms) => WaitOutcome::TimedOut,
    };
    let (status, exit_code) = match outcome {
        WaitOutcome::Exited(status) => {
            let status = status?;
            (
                if status.success() {
                    Status::Completed
                } else {
                    Status::Failed
                },
                status.code(),
            )
        }
        other => {
            #[cfg(unix)]
            if let Some(id) = child.id() {
                use nix::{
                    sys::signal::{Signal, killpg},
                    unistd::Pid,
                };
                let _ = killpg(Pid::from_raw(id as i32), Signal::SIGKILL);
            }
            let _ = child.start_kill();
            let _ = child.wait().await;
            (
                if matches!(other, WaitOutcome::Cancelled) {
                    Status::Cancelled
                } else {
                    Status::TimedOut
                },
                None,
            )
        }
    };
    let (stdout, stderr, truncated) = join_output(stdout_task, stderr_task, input_task).await?;
    Ok(ToolReport {
        status,
        exit_code,
        output: combine_output(stdout, stderr, truncated),
        truncated,
        duration_ms: started.elapsed().as_millis() as u64,
        artifact: None,
    })
}

async fn capture_output<R: AsyncRead + Unpin>(
    mut reader: R,
    cap: usize,
    sender: Option<mpsc::Sender<String>>,
    live_tail: bool,
) -> (Vec<u8>, bool) {
    let mut captured = Vec::with_capacity(cap.min(16 * 1024));
    let mut buffer = [0u8; 4096];
    let mut truncated = false;
    loop {
        let count = match reader.read(&mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(count) => count,
        };
        let remaining = cap.saturating_sub(captured.len());
        let kept = count.min(remaining);
        if kept > 0 {
            captured.extend_from_slice(&buffer[..kept]);
        }
        if let Some(sender) = &sender
            && (kept > 0 || live_tail)
        {
            let _ = sender.try_send(String::from_utf8_lossy(&buffer[..count]).into_owned());
        }
        if count > remaining {
            truncated = true;
        }
    }
    (captured, truncated)
}

async fn forward_input(
    mut stdin: tokio::process::ChildStdin,
    receiver: Option<std::sync::Arc<Mutex<mpsc::Receiver<String>>>>,
) {
    let Some(receiver) = receiver else {
        return;
    };
    loop {
        let next = receiver.lock().await.recv().await;
        let Some(input) = next else {
            break;
        };
        if stdin.write_all(input.as_bytes()).await.is_err() {
            break;
        }
        if stdin.flush().await.is_err() {
            break;
        }
    }
    let _ = stdin.shutdown().await;
}

async fn join_output(
    stdout: JoinHandle<(Vec<u8>, bool)>,
    stderr: JoinHandle<(Vec<u8>, bool)>,
    input: Option<JoinHandle<()>>,
) -> Result<(Vec<u8>, Vec<u8>, bool)> {
    if let Some(input) = input {
        input.abort();
    }
    let mut stdout = stdout;
    let mut stderr = stderr;
    let (out, err) = match tokio::time::timeout(Duration::from_secs(1), async {
        tokio::try_join!(&mut stdout, &mut stderr)
    })
    .await
    {
        Ok(result) => result.map_err(|e| SdkError::new(e.to_string()))?,
        Err(_) => {
            stdout.abort();
            stderr.abort();
            return Err(SdkError::new(
                "Output pipes remained open after the shell exited",
            ));
        }
    };
    Ok((out.0, err.0, out.1 || err.1))
}

fn combine_output(stdout: Vec<u8>, stderr: Vec<u8>, truncated: bool) -> String {
    let out = String::from_utf8_lossy(&stdout);
    let err = String::from_utf8_lossy(&stderr);
    let mut sections = Vec::new();
    if !out.trim().is_empty() {
        sections.push(format!("[stdout]\n{}", out.trim_end()));
    }
    if !err.trim().is_empty() {
        sections.push(format!("[stderr]\n{}", err.trim_end()));
    }
    let mut text = sections.join("\n");
    if truncated {
        text.push_str("\n.. output truncated");
    }
    text
}

#[cfg(test)]
mod environment_tests {
    use super::*;
    #[test]
    fn child_does_not_inherit_provider_variables() {
        for name in [
            "EXOFLOW_EXAMPLE",
            "Exocode_Api_Key",
            "GH_TOKEN",
            "BASH_ENV",
            "AWS_SECRET_ACCESS_KEY",
            "example_password",
        ] {
            assert!(protected_variable(name));
        }
        for name in ["PATH", "HOME", "LANG", "PREFIX", "CARGO_HOME"] {
            assert!(!protected_variable(name));
        }
    }
}
