# ExoFlow Agent

Native Rust client by Exocore Organization. This repository contains the chat interface, notebooks, workspace browser, local connection library and update client.

## Desktop

With a current stable Rust toolchain and the desktop libraries required by eframe, run

```sh
cargo test --locked --manifest-path exoflow-app/Cargo.toml --lib
cargo run --locked --release --manifest-path exoflow-app/Cargo.toml
```

For chat and tools, install a compatible ExoFlow TUI separately and put `exoflow-tui` on your PATH. The app connects to the local engine through `--allow-remote`. The engine and its provider integrations are distributed separately. Android packaging requires additional runtime artifacts.
