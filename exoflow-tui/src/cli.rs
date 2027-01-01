//! Non-interactive command-line operations shared by the binary entry point.

use std::io::{self, Write};

use exoflow_sdk::{GatewayOptions, chat_stream, config::get_model_catalog};
use futures_util::StreamExt;
use serde_json::{Value, json};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct CliOptions {
    pub model: Option<String>,
    pub session_id: Option<String>,
    pub choose_session: bool,
    pub storage: bool,
    pub setup_storage: bool,
    pub allow_all_tools: bool,
    pub print_query: Option<String>,
    pub initial_prompt: Option<String>,
    pub plan_mode: bool,
    pub mobile_api: bool,
    pub api_host: Option<String>,
    pub api_port: Option<u16>,
    pub api_allow_remote: bool,
    pub help: bool,
    pub version: bool,
}

pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<CliOptions, String> {
    let mut options = CliOptions::default();
    let mut args = args.into_iter().peekable();
    let mut positional = Vec::new();
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--help" | "-h" => options.help = true,
            "--version" | "-v" => options.version = true,
            "--model" | "-m" => {
                options.model = Some(required_value(&mut args, &argument)?);
            }
            "--convo" if args.peek().is_none_or(|next| next.starts_with('-')) => {
                options.choose_session = true
            }
            "--session" | "-c" | "--convo" | "--c" => {
                options.session_id = Some(required_value(&mut args, &argument)?);
            }
            "--print" | "-p" => {
                options.print_query = Some(required_value(&mut args, &argument)?);
            }
            "--storage" => options.storage = true,
            "--setup-storage" => options.setup_storage = true,
            "--plan" => options.plan_mode = true,
            "--mobile-api" | "--api" => options.mobile_api = true,
            "--api-host" => options.api_host = Some(required_value(&mut args, &argument)?),
            "--api-port" => {
                let value = required_value(&mut args, &argument)?;
                let port = value
                    .parse::<u16>()
                    .ok()
                    .filter(|port| *port != 0)
                    .ok_or_else(|| "--api-port requires a port from 1 to 65535.".to_owned())?;
                options.api_port = Some(port);
            }
            "--api-allow-remote" => options.api_allow_remote = true,
            "--yes" | "-y" | "--bypass" | "--no-permission" => {
                options.allow_all_tools = true;
            }
            "--app" | "--desktop" | "--web" | "--host" | "--port" => {
                return Err(
                    "Desktop and web interfaces have been removed. Exocode runs in the terminal."
                        .into(),
                );
            }
            other if other.starts_with('-') => return Err(format!("Unknown option: {other}")),
            _ => positional.push(argument),
        }
    }
    if options.print_query.is_none() && !positional.is_empty() {
        options.initial_prompt = Some(positional.join(" "));
    }
    if options.mobile_api
        && (options.choose_session
            || options.session_id.is_some()
            || options.initial_prompt.is_some()
            || options.print_query.is_some())
    {
        return Err("--mobile-api cannot be combined with a prompt, --print, or --convo.".into());
    }
    Ok(options)
}

fn required_value(args: &mut impl Iterator<Item = String>, option: &str) -> Result<String, String> {
    let value = args
        .next()
        .ok_or_else(|| format!("{option} requires a value."))?;
    if value.trim().is_empty() || value.starts_with('-') {
        return Err(format!("{option} requires a value."));
    }
    Ok(value)
}

pub async fn print_query(model_override: Option<String>, query: String) -> Result<(), String> {
    let settings = crate::settings::load();
    let explicit_model = model_override.is_some();
    let candidate = model_override
        .or_else(|| {
            settings
                .get("model")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| crate::settings::default_model().into());
    let models = get_model_catalog().models;
    let model = if explicit_model || models.contains(&candidate) || candidate.starts_with("ollama/")
    {
        candidate
    } else {
        models
            .first()
            .cloned()
            .unwrap_or_else(|| crate::settings::default_model().into())
    };

    let options = GatewayOptions {
        exocore_api_key: setting_string(&settings, "exocoreApiKey"),
        ..GatewayOptions::default()
    };
    let mut stream = chat_stream(
        model,
        vec![json!({"role":"user","content":[{"type":"text","text":query}]})],
        Value::Null,
        Vec::new(),
        options.clone(),
    );
    let mut stdout = io::stdout();
    while let Some(event) = stream.next().await {
        let event = event.map_err(|error| error.to_string())?;
        if event.get("type").and_then(Value::as_str) != Some("content_block_delta")
            || event.pointer("/delta/type").and_then(Value::as_str) != Some("text_delta")
        {
            continue;
        }
        if let Some(text) = event.pointer("/delta/text").and_then(Value::as_str) {
            if let Err(error) = stdout.write_all(text.as_bytes()) {
                if error.kind() == io::ErrorKind::BrokenPipe {
                    options.signal.cancel();
                    return Ok(());
                }
                return Err(error.to_string());
            }
            stdout.flush().map_err(|error| error.to_string())?;
        }
    }
    writeln!(stdout).map_err(|error| error.to_string())?;
    stdout.flush().map_err(|error| error.to_string())?;
    Ok(())
}

fn setting_string(settings: &Value, key: &str) -> Option<String> {
    settings
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

pub fn show_storage(setup: bool) -> std::io::Result<()> {
    use exoflow_sdk::config::{config_dir, data_dir};
    #[cfg(target_os = "android")]
    if setup && data_dir() == config_dir() {
        let prefix = std::env::var_os("PREFIX")
            .map(std::path::PathBuf::from)
            .filter(|path| path.is_absolute() && path.starts_with("/data"))
            .ok_or_else(|| {
                std::io::Error::other(
                    "Use Android settings to grant storage access, then restart ExoFlow.",
                )
            })?;
        let result =
            std::process::Command::new(prefix.join("bin/termux-setup-storage")).status()?;
        if !result.success() {
            return Err(std::io::Error::other(
                "Storage request failed. Private storage remains available.",
            ));
        }
        println!("Allow the Termux storage request, then restart ExoFlow and check --storage.");
        return Ok(());
    }
    #[cfg(not(target_os = "android"))]
    if setup {
        println!("Termux storage setup applies on Android only.")
    }
    println!(
        "Data       {}\nPrivate    {}\nProviders  {}",
        data_dir().display(),
        config_dir().display(),
        exoflow_sdk::config::provider_dir().display()
    );
    #[cfg(target_os = "android")]
    if data_dir() == config_dir() {
        println!(
            "Private fallback active. Run exoflow --setup-storage in Termux to request access."
        )
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn parses_print_version_and_permission_aliases() {
        assert_eq!(
            parse_args(args(&[
                "--print",
                "show current directory",
                "-m",
                "ollama/qwen",
                "-y"
            ]))
            .unwrap(),
            CliOptions {
                model: Some("ollama/qwen".into()),
                allow_all_tools: true,
                print_query: Some("show current directory".into()),
                ..CliOptions::default()
            }
        );
        assert!(parse_args(args(&["-v"])).unwrap().version);
    }

    #[test]
    fn parses_positional_agent_prompt_and_plan_mode() {
        assert_eq!(
            parse_args(args(&[
                "--plan",
                "inspect",
                "the",
                "project",
                "-c",
                "session-1"
            ]))
            .unwrap(),
            CliOptions {
                session_id: Some("session-1".into()),
                initial_prompt: Some("inspect the project".into()),
                plan_mode: true,
                ..CliOptions::default()
            }
        );
        assert_eq!(
            parse_args(args(&["--plan", "--print", "query", "ignored positional"]))
                .unwrap()
                .print_query,
            Some("query".into())
        );
    }

    #[test]
    fn rejects_missing_and_conflicting_cli_values() {
        assert!(parse_args(args(&["--print"])).is_err());
        assert!(parse_args(args(&["--model", "--yes"])).is_err());
        let print_with_session = parse_args(args(&["--print", "query", "-c", "session"])).unwrap();
        assert_eq!(print_with_session.print_query.as_deref(), Some("query"));
        assert_eq!(print_with_session.session_id.as_deref(), Some("session"));
    }

    #[test]
    fn parses_mobile_api_options_and_rejects_removed_ui_flags() {
        assert_eq!(
            parse_args(args(&[
                "--api",
                "--api-host",
                "127.0.0.1",
                "--api-port",
                "4321",
                "--api-allow-remote"
            ]))
            .unwrap(),
            CliOptions {
                mobile_api: true,
                api_host: Some("127.0.0.1".into()),
                api_port: Some(4321),
                api_allow_remote: true,
                ..CliOptions::default()
            }
        );
        assert!(parse_args(args(&["--api-port", "0"])).is_err());
        assert!(parse_args(args(&["--api-port", "65536"])).is_err());
        assert!(parse_args(args(&["--mobile-api", "prompt"])).is_err());
        assert!(
            parse_args(args(&["--desktop"]))
                .unwrap_err()
                .contains("terminal")
        );
        assert!(
            parse_args(args(&["--port"]))
                .unwrap_err()
                .contains("terminal")
        );
    }
    #[test]
    fn convo_optional_id() {
        assert!(
            parse_args(args(&["--convo", "--plan"]))
                .unwrap()
                .choose_session
        );
        assert_eq!(
            parse_args(args(&["--convo", "abc"]))
                .unwrap()
                .session_id
                .as_deref(),
            Some("abc")
        );
        assert!(parse_args(args(&["--session"])).is_err());
    }
}
