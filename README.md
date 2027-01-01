# ExoFlow

**A Rust coding agent for the terminal and native app.**

Made by [Exocore Team](https://github.com/Exocore-Organization)

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Language: Rust](https://img.shields.io/badge/language-Rust-orange.svg)](exoflow-tui/Cargo.toml)

## Overview

The Rust terminal owns all provider requests, credentials, permissions, tools and conversation state. The native Rust app is a separate process. It starts or attaches to `exoflow-tui --allow-remote` on authenticated localhost. On Android the app prepares Ubuntu with its own PRoot launcher.

```sh
scripts/build.sh tui linux
scripts/build.sh app linux
scripts/build.sh both linux
```

Run `target/release/exoflow-app` from a project directory or use `target/release/exoflow-tui` directly. The Linux DEB adds the `exoflow` alias. Use `--session ID` in the standalone TUI for saved sessions. The companion backend owns the GUI session.

See [split runtime and test builds](docs/new/SPLIT_RUNTIME.md), [Android instructions](docs/new/ANDROID_NATIVE.md) and [separate network pairing](docs/new/PAIRING.md). The GUI connection never requires opening an external listener.

## Features

- **Interactive terminal UI** with a transcript view, streaming responses,
  status information, and an optional pixel fox mascot.
- **Multiple ways to run**: interactive chat, positional prompt, one-shot
  `--print` / `-p`, read-only `--plan`, and session resume with `--session`.
- **Local coding tools**: `read`, `create`, `write`, `shell`, `glob`, `grep`,
  `tree`, `memory`, and `ask_question`.
- **Web tools**: page fetching, web search across Brave, Bing, and DuckDuckGo,
  and Wikipedia lookup.
- **Sessions and memory**: saved conversations, project context, persistent
  memory, and configurable context budgets.
- **Subagents**: configurable worker count for parallel subtask execution.
- **MCP support**: connect and manage Model Context Protocol servers.
- **Slash commands** including `/access`, `/chat`, `/clear`, `/context`,
  `/convo`, `/help`, `/init`, `/plugins`, `/model`, `/new`, `/queue`, `/reset`,
  `/settings`, `/skills`, `/subagents`, `/theme`, and `/verify`.
- **Providers**: [ExoLlmAI, Exocore and custom providers](docs/new/PROVIDERS.md).

## Requirements

- Rust 1.88 or newer (edition 2024)
- A terminal with ANSI escape sequence support
- `bash` on `PATH` for the `shell` tool

## Build

```sh
git clone https://github.com/Exocore-Organization/Exoflow.git
cd Exoflow
scripts/build.sh both linux
```

The desktop binaries are in `target/release/`. Packages are in `target/dist/split/`.

## Usage

```sh
# Start the interactive terminal chat
exoflow

# Start with a configured model
exoflow --model custom/my-model

# Send a single prompt and print the answer
exoflow --print "Explain this project"

# Start a positional prompt in read-only planning mode
exoflow --plan "Design a caching layer"

# Resume a saved session
exoflow --session <session-id>

# Allow tool access for this run (review before using)
exoflow --yes
```

Run `exoflow --help` for the complete option list.

## Configuration

ExoFlow stores its configuration and session data under `~/exocore/exoflow/` by default.
Set `EXOFLOW_HOME` or `EXOFLOW_DATA_DIR` to use a different directory. Settings
are saved to `settings.json` and can be changed from the interactive session
with `/settings` and `/model`.

Use `/models` to inspect available providers. Private model endpoints and credentials are excluded from public builds.

## Project Layout

- `exoflow-tui/` contains the terminal, local host, SDK and updater.
- `exoflow-app/` contains the native client, assets, Android launcher and provisioning.
- `exoflow-link/` contains the authenticated transport shared by both executables.
- `scripts/` contains the build selectors and package checks.

## Contributing

Contributions are welcome. Read [POLICY.md](POLICY.md) for contribution,
responsible-use, and security guidelines.

## Security

Report vulnerabilities privately through
[GitHub Security Advisories](https://github.com/Exocore-Organization/Exoflow/security/advisories/new).
See [POLICY.md](POLICY.md#security-policy) for details.

## License

ExoFlow is open-source software released under the [MIT License](LICENSE).

Copyright (c) 2026 Exocore Team.
