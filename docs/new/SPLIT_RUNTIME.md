# ExoFlow Agent split runtime

The desktop client starts one companion process or attaches to a matching local backend. In the Android app, install Ubuntu from the signed package before connecting. The Kotlin reference, original Flutter checkout and original design assets remain separate from the runtime. The combined process prototype remains in local development history.

## Source ownership

| Folder | Responsibility |
| --- | --- |
| `exoflow-tui/` | Rust CLI, Ratatui, the SDK, provider requests, permissions, tools, context, history, tasks, plugins and the local session host |
| `exoflow-app/` | Native Rust egui client, Kitsu, workspace and conversation views, runtime controls, Android bridge and Ubuntu installation |
| `exoflow-link/` | Authenticated, versioned loopback framing and local key management. No provider or GUI dependency |
| `scripts/` | Profile selection, package assembly and host verification |

The two Cargo projects can be built independently. Keep the sibling link crate available. Neither the standalone TUI nor the Ubuntu TUI links egui. The app uses reqwest for the optional HTTPS peer connection. It has no exoflow-sdk or Ratatui dependency. Ubuntu and the TUI are separate payloads in the Android package, with the GUI and TUI executing as separate processes.

## Running on Linux

```sh
scripts/build.sh both linux
target/release/exoflow-app
```

To run a normal terminal session use `target/release/exoflow-tui`. To host a session explicitly, start `target/release/exoflow-tui --allow-remote` from your project before opening the app. This mode runs without rendering a second terminal. The normal desktop launcher starts in the current project, or creates a workspace folder when launched directly from home.

The app uses **Runtime & connections** (Ctrl+,) for auto-start, stop and reconnect controls. Closing an idle desktop window shuts down a companion that it started. An independently started TUI remains available. The explicit Stop control tells the connected host to save and stop. Linux data stays under `~/exocore/exoflow/` unless a supported profile override is set. Select your model with `/models` and review approvals in the app. Do not run a publicly reachable tunnel to the local port.

## Session transport

The local mode binds IPv4 loopback at port 3210. The app and TUI authenticate with Noise NNpsk0 using a random, per-profile 32-byte key. On Linux the key is kept in the private runtime directory. The Android launcher supplies the key to its child over stdin. The encrypted transport limits the size of a request to 128 KiB and the snapshot to 2 MiB. Modal IDs prevent acting on an expired dialog. A failed request is never automatically submitted again. Reconnecting requests the current state. Closing tool cards does not edit the model conversation.

The GUI receives bounded snapshots and revision updates. Provider login, conversation switching, file attachments, file operations and plugin prompts pass through the TUI session reducer. An unavailable or incompatible local service is an error. The app cannot fall back to its own provider or silently authorize a tool. The separate network pairing workflow of the standalone TUI remains distinct from the local GUI link. The Ubuntu guest disables that second listener.

## Build profiles

| Command | Result |
| --- | --- |
| `scripts/build.sh tui linux` | A terminal DEB with the `exoflow` alias |
| `scripts/build.sh app linux` | GUI DEB depending on the matching terminal DEB |
| `scripts/build.sh both linux` | One DEB with both executables |
| `scripts/build.sh both windows` | Portable x86-64 EXEs with the GUI beside the TUI |
| `scripts/build.sh app android arm64 debug` | Android ARM64 application with the Ubuntu guest TUI |
| `scripts/build.sh tui android arm64` | Standalone GNU ARM64 TUI for the Ubuntu environment |

Build the Windows variants using the `x86_64-pc-windows-gnu` target and MinGW-w64. Use `scripts/check-windows.sh --zip both` to check imports and create the portable ZIP. There is no Windows installer in this test distribution. Linux and Windows outputs are under `target/dist/split/`. Choose either the combined DEB or the pair of separate DEBs. The standalone client requires an available TUI to do work. See [Android setup](ANDROID_NATIVE.md) for the guest toolchain, APK path, source notices and device checklist.

## Reproducing checks

```sh
for project in exoflow-link exoflow-app exoflow-tui; do
    (cd "$project" && cargo fmt --all -- --check && cargo check --locked --workspace && cargo clippy --locked --workspace --all-targets && cargo test --locked --workspace)
done
EXOFLOW_TEST_TUI="$PWD/target/release/exoflow-tui" cargo test --manifest-path exoflow-link/Cargo.toml --test runtime -- --ignored
scripts/check-linux.sh target/dist/split/*-deb-both-*.deb
```

Use a disposable profile for tests. The package checks isolate HOME and need Xvfb, xdotool, FFmpeg, OpenSSL, Python 3, Mesa and a free local port 3210. The GUI integration test uses a local TLS provider fixture and checks the contents of a real temporary file. It also checks idle process exit, attach, restart, permission boundaries and that restoration does not replay the request. The tests do not require private provider credentials.

## Scope of this build

Android runs an in-app Ubuntu Base environment. A separate Termux installation is unnecessary. The Android PRoot binaries come from the Termux project's packages, with sources and notices recorded in [the component inventory](PROOT_SOURCES.md). No ExoFlow agent logic runs in Flutter, a WebView or Node.js. Platform Java glue covers NativeActivity, notifications, network information, explicit pairing clipboard actions and insets.

The live DeepSeek free provider passed the guest file-read test under QEMU. Physical Android behavior, other live providers, Windows execution, store distribution and upgrade installation remain unverified. The split client has local runtime controls. See [Remote devices](PAIRING.md) for optional manual pairing and [the app gallery](ui-2027/README.md) for appearance, syntax and memory. See [official updates](UPDATES.md) for the native About ExoFlow screen, signed delta checks and release prerequisites. The TUI retains its provider management, explicit remote-host workflow and updater commands. See [test results](SPLIT_QA.md) for build evidence.
