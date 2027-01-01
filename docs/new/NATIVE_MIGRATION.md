# ExoFlow Agent native migration

> Historical report for the combined application. Use the [current split runtime guide](SPLIT_RUNTIME.md) for builds, paths and verification.

Exocore Organization · engineering build · 31 December 2026

## Run the application

The workspace builds the standalone Rust TUI and the native Rust GUI. Run commands from the checkout. The desktop package installs into `/usr/bin`. Run either executable from the project you want to grant access to. In the app, **Workspace → Open** selects a project.

```sh
scripts/build.sh                 # interactive desktop profile selection
scripts/build.sh tui linux
scripts/build.sh app linux
scripts/build.sh both linux
scripts/build.sh tui windows
scripts/build.sh app windows
scripts/build.sh both windows
scripts/check-windows.sh --zip   # all three Windows builds, or add one profile name
scripts/build.sh app android arm64 debug
```

The selector's Cargo equivalents are below. Building the TUI alone excludes the graphical stack. Both binaries link the same library. Packaging places the chosen binaries and applicable licenses in `target/dist`.

```sh
cargo build --release --locked -p exoflow --no-default-features --features tui --bin exoflow
cargo build --release --locked -p exoflow --no-default-features --features app --bin exoflow-app
cargo build --release --locked -p exoflow --no-default-features --features tui,app --bin exoflow --bin exoflow-app
```

- **Linux x86-64** requires a C toolchain, Rust compatible with the lockfile, CMake, pkg-config, binutils, file and dpkg tools. The GUI uses OpenGL with X11 or Wayland. Each DEB is an alternative profile of the same package. Use the package manager to install a chosen DEB. The package derives the libc floor from the binaries. Older distributions can build from source.
- **Windows x86-64** uses the GNU Rust target and MinGW-w64. Install the `x86_64-pc-windows-gnu` Rust target, provide `x86_64-w64-mingw32-gcc` and matching binutils on PATH and run the Windows selector from Bash. Run `exoflow-app.exe` for the GUI or `exoflow.exe` for the terminal. The Bash verification helper uses file, objdump and sha256sum. With zip and unzip installed, its optional `--zip` mode creates one portable archive per selected profile with licenses and checksums. Extract the chosen ZIP before launching the executable. A signed Windows installer remains a release requirement.
- **Android ARM64** has a single-ABI APK. See [Android build, signing and device tests](ANDROID_NATIVE.md). The local engine runs from the packaged library with the original application ID. Keep installed Flutter data intact until a compatible package signed by the original owner is available. A debug key cannot authorize a production upgrade. Termux remains a separate TUI build.

The standard Rust toolchain, Android SDK and platform compilers build the product. Flutter, Dart, a webview, Node.js, proot, Ubuntu and OpenCode are absent from the native application. Android's Java code binds NativeActivity, the operating system service, Keystore, permissions and installer. The Rustls Android trust verifier uses JVM support and the Kotlin standard library. All interface drawing and agent decisions run in Rust.

## Audit and checkpoint

| Source inspected | Findings and migration decision |
| --- | --- |
| `~/Documents/mobile` | The original Flutter tree has no Git metadata. A local private copy was retained outside the product. Its home screen and model sheet implement the drawer, settings, Chat/Agent switch, greeting, suggestions, Kitsu, bubble conversation and selection. The client used an HTTP endpoint defaulting to loopback port 3210, bearer authorization and streamed events. The server owned sessions, usage, profiles, tasks and project data. There was no independent Flutter chat database in this checkout. |
| Rust `a058c9f` | Clean working tree at inspection. Local branch `checkpoint/pre-native-a058c9f` preserves the starting point. The existing engine already supplied providers, token accounting, queued follow-ups, context compaction, tools, tasks, review, background jobs, MCP and skills. The mobile server CLI switch ended in an error. |
| ExoMotion `3ffe692` | The existing Rust app uses eframe and egui with WGPU. ExoFlow shares the native UI framework, using Glow for a lighter renderer and OpenGL ES. ExoMotion's checked-out release path had metadata and checksum handling. ExoFlow adds a separate signed manifest and verified reconstruction path. |
| cl0udly-mobile `296e460` | The reference checkout is outside the Rust project. See [runtime source review](../android-runtime-reference.md) for lifecycle, target SDK, provisioning, GPL and platform decisions. |

The pre-change inventory covered 41 mobile files, 130 ExoFlow files, 586 ExoMotion files and 423 reference files. These counts cover the selected source and documentation inputs. The audit used per-file inventories, source hashes, symbol extraction, review of the relevant implementations and executable baselines. No original Flutter sources were copied into the product. The original Kitsu, organization logo and font families ship under `assets/` with the font licenses. The report does not certify a manual line-by-line review of every related checkout.

## Shared behavior

| Layer | Implementation and boundaries |
| --- | --- |
| Agent and events | `src/lib.rs` exposes the existing agent. `src/main.rs` and `src/app.rs` are entry points. `terminal::App` and `ChatEvent` handle streaming, permission decisions, questions, providers, tool history, tasks and model context for both. No second inference loop is introduced. |
| Native UI | `src/terminal/native/view/` renders the navigation, filtered conversation drawer, editor, bubbles, expanding tool rows, workspace, prompts and settings. It retains separate UI state for scrolling, text and attachments. Below 980 logical pixels the navigation moves to a drawer. At 1220 pixels and above the workspace can remain visible. Short layouts compress the greeting and cards. The mascot yields space when the keyboard reduces the viewport. |
| Chat and Agent | Chat maps to read-only planning. Agent follows the selected access policy. A typed partial slash command completes before sending. Files are bounded UTF-8 workspace attachments. Arbitrary media and Android document-provider attachment parity remain open. |
| Shared session | Use `exoflow --session ID` and `exoflow-app --session ID`. A per-session file lock permits one active writer. Versioned session JSON is the durable interchange. A second view refreshes committed turns, with pending input retained. The other process does not mirror every in-flight token. Remote protocol v1 provides bounded live snapshots. Workspace changes need explicit local selection. Stored transcript metadata cannot authorize a directory switch. |
| Task controls | `/pause` waits at the next model or tool boundary. `/resume` continues. Stop cancels work and resolves outstanding permissions safely. `/retry` restores a prompt for editing. Restart loads persisted state without re-executing saved tool calls. An interrupted operation may require manual inspection before retry. |
| Runtime and remote | Open **Settings → Runtime, Allow Remote & updates** or use Ctrl+comma. The in-process runtime starts once, or waits for Start when auto-start is off. A paired owner can read bounded recent chat and propose prompts for explicit approval in Plan mode. Pairing grants no shell. See [pairing and revocation](PAIRING.md). The old plaintext transport and token are not reused. |
| Notifications | On Linux, an unfocused app can call `/usr/bin/notify-send` after work ends. Android uses a foreground service for eligible active work. Actual device notification delivery, Windows notification support and desktop tray behavior have not been verified. |
| Updates | See [trust model, offline verification and release commands](UPDATES.md). The canonical origin is [Exocore-Organization/Exoflow](https://github.com/Exocore-Organization/Exoflow). Client installation requires a pinned release trust key. The local engineering build has none. |

## Data migration

The native app uses the TUI profile. See [storage and checkpoints](STORAGE.md). On Linux, application state remains under `~/exocore/exoflow` with provider metadata in the separate existing `~/exocore/exFlow` directory. The host retains existing conversations, project paths, settings and usage. Starting the native app does not transfer another host's private data to a phone.

The Android bridge reads only the legacy UI preferences for an authorized same-identity upgrade. A desktop test or backup workflow can also supply a JSON object containing `themeChoice`, `accentIndex`, `petEnabled`, `syntaxTheme`, `shellStyle`, `chatTextSize` and `collapseStepsWhenDone`.

```sh
exoflow --import-mobile /private/location/ui-preferences.json
exoflow --rollback-mobile
```

The import accepts a bounded file, validates values, ignores credentials and preserves existing native choices. The version 1 backup at `migrations/mobile-ui-v1.json` records the previous and merged visual settings. Reruns are idempotent. Rollback refuses to replace settings that have changed since import. Pair again using HTTPS. Do not put keys in the preferences file. [Linux Secret Service](KEYRING.md), [Windows DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) and [Android Keystore](ANDROID_NATIVE.md) protect the SDK vault key on supported systems. A private-file fallback remains available for Linux installations without the desktop helper.

## Reproduce the checks

Run in a disposable profile. The GUI and terminal integration tests create their own private workspaces and temporary TLS identities. The HTTPS fixture makes provider behavior deterministic. It cannot establish real provider quotas or availability.

```sh
cargo fmt --all -- --check
cargo check --locked --workspace
cargo check --locked --no-default-features --features app --bin exoflow-app
cargo clippy --locked --workspace --features app --all-targets -- -D warnings
cargo test --locked --release --workspace --no-default-features --features tui,app -- --test-threads=1
python3 -B tests/native_session.py target/release/exoflow
python3 -B tests/native_gui.py target/release/exoflow-app /tmp/exoflow-shots
python3 -B tests/native_gui.py target/release/exoflow-app /tmp/exoflow-green --default-ui
scripts/check-linux.sh target/dist/exoflow-linux-x86_64-deb-both-v0.1.0.deb
scripts/check-windows.sh both
(cd target/dist && sha256sum --check --strict *.sha256)
python3 -B tests/measure_pty.py target/release/exoflow
python3 -B tests/stress_pty.py target/release/exoflow 600
```

The Linux GUI test needs Xvfb, xdotool, OpenSSL, Mesa and FFmpeg. It sends real input to a new isolated display, captures the visible windows, verifies a random file value in the tool result and tests clean exit and recovery. With the sibling terminal present it also opens the same session, renames it in both directions and submits another read from the terminal. The remote test verifies that a prompt is held until its owner accepts it, then checks the session over TLS and revokes the device.

## Visual evidence

**Default Exocore green** · [Desktop](native/green-1440.webp) · [Narrow](native/green-390.webp) · [Expanded tool](native/green-details.webp) · [Runtime controls](native/green-runtime.webp)

A separate Linux run opened the standalone app and attached the standalone terminal with no appearance settings. It passed the same onboarding, resize, tool disclosure and session checks as the purple comparison run.

The original Flutter captures use the Flutter test engine with the original widget tree, Kitsu and loaded Roboto and Material fonts. The Flutter harness reported a six-pixel overflow in the reference and rendered a masked or incomplete model control. The native captures come from the Linux executable using Xvfb and software OpenGL at 1×. Purple is a selectable accent used to compare against the Flutter reference. The native default accent is green. SHA-256 hashes of both Kitsu and the organization logo match the original Flutter assets. Phone-sized images demonstrate layout only.

| Logical pixels | Flutter baseline | Rust window |
| --- | --- | --- |
| 360 × 844 | [Flutter](native/flutter-360.webp) | [Native](native/native-360.webp) |
| 390 × 844 | [Flutter](native/flutter-390.webp) | [Native](native/native-390.webp) |
| 768 × 844 | [Flutter](native/flutter-768.webp) | [Native](native/native-768.webp) |
| 1024 × 844 | [Flutter](native/flutter-1024.webp) | [Native](native/native-1024.webp) |
| 1440 × 844 | [Flutter](native/flutter-1440.webp) | [Native](native/native-1440.webp) |
| 844 × 390 | Landscape | [Native](native/native-landscape.webp) |

[Side by side at 390](native/compare-390.webp) · [Runtime and Allow Remote](native/native-runtime.webp) · [File tool](native/native-read.webp) · [Restored](native/native-restored.webp) · [Attached terminal and app](native/native-synced.webp) · [Original terminal](native/baseline-tui.webp) · [Current terminal](native/terminal.webp)

The Linux GUI test typed a prompt in two parts, resizing between keystrokes. It checked the complete prompt at the provider boundary. It clicked the right edge of both the tool group and its child, then compared the transcript pixels after another resize and a parent collapse and reopen. The fixture received exactly two provider requests for the file read, one to request the tool and one to consume its result.

[Wide draft](native/native-draft-wide.webp) · [Narrow draft](native/native-draft-narrow.webp) · [Tool group](native/native-group.webp) · [Expanded result](native/native-details.webp) · [Wide result](native/native-details-wide.webp)

The terminal images use the existing Ratatui snapshot backend. The images intentionally exclude private workspaces and credentials. There is no simulated foreground notification or update download. Those screenshots require a suitable Android device and an authorized compatible signed release.

## Runtime and package verification

[First launch](native/native-onboarding.webp) · [Launch with auto-start off](native/native-stopped.webp) · [Start](native/native-started.webp) · [Stop](native/native-stopped-again.webp)

The startup smoke test entered a username, disabled automatic startup, relaunched, started the runtime, enabled automatic startup, stopped and relaunched again. No model requests occurred during setup. These images show an isolated test CA, which intentionally prevented the updater from reaching GitHub. A separate run using the normal platform trust store returned **ExoFlow v0.1.0 is current on the selected channel**.

| Check | Observed result |
| --- | --- |
| Release workspace tests | 349 passed across the application (243), SDK (98) and updater (8). Seven opt-in cases were skipped by the default harness. A subprocess for the TLS integration test is counted once. Documentation tests passed. |
| Additional coverage | Ran the offline folder regression, 1,000/10,000-event benchmark and live update metadata check separately. The ExoLlmAI and ExoMotion live fixtures were not run for this migration. |
| Quality gates | Formatting, workspace check, app-only check and strict Clippy on the shared app and terminal passed. The separate release tool passed its strict Clippy and offline test workflow after a fixed-size chunk lint was resolved. The TUI dependency tree excludes eframe, egui, winit, Glow and WGPU. |
| App and terminal | Extracted the native executables from the combined Linux package. The GUI read a file containing a random marker and returned it through a tool result. The saved session reopened without another generation. A terminal attached to the same ID and wrote a second completed turn visible in the GUI. The separate Linux app package also passed the file-read and restart smoke test. |
| Access | The loopback test rejected anonymous access, a slash command and a duplicate proposal. The test explicitly entered `/remote accept` in the owner terminal to continue in Plan mode. The test changed the file after pause and checked the new contents after resume. The revoked token returned HTTP 403. The untrusted TLS and encrypted-reconnect tests passed. |
| Installer and update integrity | DEBs were unpacked into temporary directories without elevation. The combined DEB was signed and verified locally using a disposable release manifest key. No production trust or platform private key was used. Windows checks covered the PE subsystem, architecture, imported DLLs and checksums. Negative tests on a temporary copy rejected an extra executable, an incomplete manifest and a symlink. ARM64 APK checks covered the package ID, SDK levels, ABI, ZIP and ELF alignment, debug certificate and rejection of a modified copy. D8 8.9.27 replaced the older compiler that warned about Kotlin 2.1 metadata. |

### Measurements

Single Linux x86-64 host with an Intel Celeron N5100 and approximately 7.5 GiB of RAM. The CLI figures are medians of three disposable-profile runs. The native desktop test used Xvfb and software rendering. The measurements are observations on this machine, not guaranteed improvements or measurements of Android performance.

| Metric | Original TUI | TUI in combined release | Native desktop |
| --- | ---: | ---: | ---: |
| Executable bytes | 13,946,720 | 15,942,536 | 28,460,608 |
| Startup, ms | 12.006 | 7.608 | 382.3 to mapped window |
| Idle RSS, KiB | 8,920 | 9,828 | 135,812 |
| Peak RSS, KiB | 8,920 at idle | 9,828 at idle | 141,072 after read and resizes |
| Idle CPU, one core | 0.0% | 0.0% | 8.33% over three seconds |
| Slash output, ms | 0.260 | 0.397 | Unmeasured |
| Prompt to saved response, ms | Unmeasured | Unmeasured | 68.9 with local TLS fixture |

The final standalone run used the local `exoflow` and `exoflow-app` commands after compilation stopped. The Linux GUI used the default green appearance and Mesa software rendering. The three-second idle sample includes UI activity and the CPU percentages are relative to one core.

| Standalone Linux v0.1.0 | Startup | Idle RSS | Observed peak RSS | Idle CPU | Interaction |
| --- | ---: | ---: | ---: | ---: | --- |
| TUI | 7.555 ms median | 10,060 KiB | 10,060 KiB at idle | 0.0% | 0.455 ms to slash output |
| App | 167.8 ms to window | 136,224 KiB | 141,752 KiB after resize and file read | 7.33% | 69.6 ms to saved response on loopback |

The standalone window mapped in 167.7 ms on restore. The combined GUI mapped in 166 ms on its restore pass. The standalone app in the default theme mapped in 376.2 ms, with 136,388 KiB idle RSS, 141,720 KiB peak RSS and 18.99% idle CPU over three seconds while cross-compiling Windows. A repeat of the combined package test under concurrent compilation reached 27.21% idle CPU with software rendering. Hardware GPU behavior, background energy use, real provider latency and memory under Android pressure remain unmeasured.

| Tool events, 512 bytes each | Ingest | First frame | Warm median | Warm p95 | Collapsed rows |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1,000 | 4.648 ms | 0.712 ms | 0.470 ms | 0.525 ms | 1 |
| 10,000 | 45.997 ms | 0.713 ms | 0.460 ms | 0.502 ms | 1 |

The terminal benchmark uses the Ratatui test backend at 100 × 32. It measures rendering in memory. It excludes physical terminal output and provider time.

### Local build outputs

Sizes below are bytes in this checkout at v0.1.0. The desktop executables are x86-64 release builds. The last column measures the DEB for Linux, the portable ZIP for Windows and the debug APK for Android. Each package has a sibling SHA-256 file in `target/dist`. All seven matched the final bytes. Keep the original app and its data intact when testing. These are local engineering artifacts without production signing.

| Profile | Terminal | GUI | Package |
| --- | ---: | ---: | ---: |
| Linux TUI | 15,396,456 | — | 4,650,320 |
| Linux app | — | 28,456,496 | 9,146,404 |
| Linux both | 15,942,536 | 28,460,608 | 13,981,540 |
| Windows TUI | 18,088,448 | — | 7,754,566 |
| Windows app | — | 33,385,984 | 14,567,996 |
| Windows both | 33,611,264 | 33,385,984 | 29,207,588 |
| Android ARM64 debug | — | Packaged library | 48,804,470 |

The Windows combined profile compiles both entry points with GUI features. The standalone Windows GUI and both executables in the combined Windows profile exceed 30 MB. Select the TUI-only build to exclude the graphics stack. The native Android debug package includes the platform bridge, trust verifier and uncompressed ARM64 library. No production APK size was measured.

### Known limits and release gates

- Native rendering is verified on Linux. The desktop layout, current model control, active Agent default and app branding differ in places from the Flutter reference. Exact visual and feature parity is still open. The Flutter test baseline is a widget-engine capture.
- Remote clients currently receive recent messages and may propose a prompt. Attachments, remote project management and complete compatibility with the old Flutter HTTP API are outstanding. The terminal and desktop views synchronize completed local turns through storage. Long-running partial text is local to its owning view.
- Desktop notifications require Linux notification support. Windows tray, notification and installed upgrade behavior remain open. The Windows binaries have not been launched on Windows. No physical Android device or emulator was available. Verify the IME, cutouts, system text scaling, foreground notification, Keystore round trip, Stop while backgrounded and package replacement on a disposable device.
- Only trusted packaged native code runs locally in the Android app. A full Linux shell, arbitrary untrusted executable extensions and desktop-only integrations are unavailable on that target. The phone requires a configured provider or approved host. There is no first-launch root filesystem download.
- The default runtime includes no private free-provider bundle, credentials or publisher key. Real in-app signed updates, recovery after an interrupted OS install, automatic cleanup of previous versions and a production-signed Android upgrade remain release work. No release was pushed or published.
