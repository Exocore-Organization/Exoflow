pub mod cli;
mod migration;
mod parser;
mod prompts;
mod settings;
pub mod terminal;
mod ui;

pub async fn run_cli() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.first().is_some_and(|a| a == "--allow-remote") {
        if args.len() != 1 {
            eprintln!("Use exoflow-tui --allow-remote on its own.");
            std::process::exit(2)
        }
        if let Err(error) = terminal::runtime::serve().await {
            eprintln!("ExoFlow runtime: {error}");
            std::process::exit(1)
        }
        return;
    }
    let result = match args.first().map(String::as_str) {
        Some("--update") => Some(
            exoflow_updater::cli(
                exoflow_sdk::config::config_dir(),
                &args
                    .get(1..)
                    .filter(|a| !a.is_empty())
                    .map_or_else(|| "status".to_owned(), |a| a.join(" ")),
            )
            .await,
        ),
        Some("--import-mobile") => Some(
            args.get(1)
                .ok_or_else(|| "Expected a preferences JSON file".to_owned())
                .and_then(|p| migration::file(std::path::Path::new(p)).map_err(|e| e.to_string())),
        ),
        Some("--rollback-mobile") => Some(migration::rollback().map_err(|e| e.to_string())),
        _ => None,
    };
    if let Some(result) = result {
        match result {
            Ok(msg) => println!("{msg}"),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1)
            }
        }
        return;
    }
    let options = match cli::parse_args(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{error}\nUse --help for usage.");
            std::process::exit(2);
        }
    };
    if options.help {
        println!(
            "ExoFlow\n\nUsage: exoflow [options] [prompt]\n\nOptions:\n  --model, -m MODEL        Start with a configured model\n  --convo [ID]             Browse or resume saved conversations\n  --session, -c ID         Resume a saved session\n  --print, -p QUERY        Send one query and print the response\n  --storage                Show data and private paths\n  --setup-storage          Request Termux shared storage access\n  --plan                   Restrict a prompt session to read-only planning\n  --allow-remote          Run the local GUI backend on 127.0.0.1:3210\n  --mobile-api, --api      Host a paired session from the terminal\n  --update ACTION         Check, download or install signed releases\n  --import-mobile FILE    Import Flutter UI preferences JSON\n  --rollback-mobile       Restore preferences before import\n  --api-host HOST          Set the mobile API bind address\n  --api-port PORT          Set the mobile API port (default 3210)\n  --api-allow-remote       Allow a non-loopback API bind\n  --yes, -y                Allow workspace edits for this run. Sensitive tools still ask\n  --bypass                 Alias for --yes\n  --no-permission          Alias for --yes\n  --version, -v            Show version\n  -h, --help               Show this help"
        );
        return;
    }
    if options.version {
        println!("ExoFlow v{}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if options.storage || options.setup_storage {
        if let Err(error) = cli::show_storage(options.setup_storage) {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    let remote = if options.mobile_api {
        let Ok(ip) = options
            .api_host
            .as_deref()
            .unwrap_or("127.0.0.1")
            .parse::<std::net::IpAddr>()
        else {
            eprintln!("Choose a specific IP address");
            std::process::exit(2)
        };
        if !ip.is_loopback() && !options.api_allow_remote {
            eprintln!("A non-loopback IP requires --api-allow-remote");
            std::process::exit(2)
        }
        Some(std::net::SocketAddr::new(
            ip,
            options.api_port.unwrap_or(3210),
        ))
    } else {
        None
    };
    if let Some(query) = options.print_query {
        if let Err(error) = exoflow_sdk::config::migrate_legacy_config_dir() {
            eprintln!("Storage migration failed. {error}");
            std::process::exit(1);
        }
        if let Err(error) = cli::print_query(options.model, query).await {
            eprintln!("Error: {error}");
            std::process::exit(1);
        }
        return;
    }
    let plan_mode = options.plan_mode;
    if let Err(error) = terminal::start(
        options.model,
        options.session_id,
        options.choose_session,
        options.allow_all_tools,
        options.initial_prompt,
        plan_mode,
        remote,
    )
    .await
    {
        eprintln!("Error: {error}");
        std::process::exit(1);
    }
}
