# ExoFlow app · Original and 2027

> Historical captures from build 4007. See [interactive replies and the new 2027 theme](../interactive/README.md) for the current version.

Open **Settings → Appearance** or enter `/theme` in the app. **Original** is the default. Select **2027** for a striped sunset, waterfront skyline, palms and a plum or peach reading surface. The landscape fades during a conversation or when the window gets short. The colors follow System, Light or Dark. The app no longer shows a separate accent picker. The app saves this choice and the code palette independently in `runtime/appearance.json`. The standalone terminal keeps its own theme controls.

| Original | 2027 | Appearance |
| --- | --- | --- |
| ![Original app home](390.webp) | ![2027 app home](2027.webp) | ![Appearance selector](appearance-2027.webp) |

[Wide sunset](2027-wide.webp) · [Landscape](2027-landscape.webp) · [Model picker](models-2027.webp) · [Usage](usage-2027.webp) · [Options](options.webp)

## Code and conversations

| JavaScript block | Saved conversations |
| --- | --- |
| ![Markdown and Copy code](read.webp) | ![History and three-dot menu](history.webp) |


Open **Settings → Syntax** or enter `/syntax`. Tap any palette to preview the same Rust snippet above the list. The list stays open while you compare options. **Apply syntax** saves the selection. Closing the screen discards the preview.

Each fenced code block has its own language header and **Copy code** action. Copy preserves indentation and line breaks and excludes the Markdown fences. A streaming block can be copied before it finishes. Use the response copy button for the whole message.

- Open **…** next to one of your messages to edit, copy or resend it. **Edit** fills an empty composer. Send the edited text as a new turn to preserve history. **Resend** uses the displayed text and leaves any unrelated draft and attachments in place. Review slash commands in the composer before sending.
- Open **…** next to a saved chat for rename, archive, selection or delete. Choose **Archived** to restore a chat. Batch actions support up to 32 conversations. Deletion requires confirmation and covers the selected local session and recovery copy. Independent exports and original legacy project files are left alone. Finish queued or active work before changing history.
- A temporary alert shows terminal information and errors. Tap the alert for the full report, then close it with the cross or Escape. Tool failures remain in the expandable tool history. Permission requests stay in their own dialogs.
- The plus button opens attachments and settings. Start a chat in the drawer or change the model from the header. Neither operation requires an extra trip through the plus menu.

The Rust renderer in [fox.rs](../../../exoflow-app/src/native/view/fox.rs) draws Kitsu independently of the launcher artwork. Tap for a happy reaction. Kitsu can blink, hop, glance around or doze and can bring out a miniature laptop, book or magnifier while a turn runs. The animation is decorative. Status text comes from the actual session. Disabling motion or losing focus stops automatic pose changes.

## Official icon

The [original green fox](../../../exoflow-app/assets/exoflow.png) is the source of the 256 px desktop and 192 px Android resources. Linux uses the same image for the native window and the desktop entry. Windows embeds it in the application’s PE resources. Android references the launcher mipmap from its manifest and keeps a separate monochrome notification glyph. The TUI stays independent of graphics assets.

| Syntax preview | Active turn | Expanded tool |
| --- | --- | --- |
| ![Preview before applying](syntax-preview.webp) | ![Kitsu waiting for the model](thinking.webp) | ![File read details](details.webp) |

## Workspace and plugins

Open the folder to change projects, browse or filter files, attach up to five files, inspect a diff, or switch between Conversation, Subagents and Tasks. The drawer now offers **Skills & plugins**, **Remote devices** and **Memory**. The Terminal shortcut was removed from the drawer. Select any plugin tab directly and search for entries.

| Workspace | Plugin list | MCP |
| --- | --- | --- |
| ![Workspace and attachments](workspace.webp) | ![Plugin search](plugins.webp) | ![MCP server list](mcp.webp) |

## Runtime, devices and memory

Start the [local runtime](../SPLIT_RUNTIME.md) first. The app can start or attach to a local TUI. Android installs the bundled Ubuntu environment and TUI inside the app.

- Open **Remote devices** or `/devices` and select **Add a computer**. Follow the [HTTPS pairing instructions](../PAIRING.md) for the host address, token and certificate. The remote view shows recent messages and accepts text proposals for host review. One connection is kept in memory. Disconnect to end it. There is no QR scanner.
- Open **Memory** or `/memory` to browse, search, create and edit global Markdown notes shared with the local agent. New names use lowercase letters and spaces become hyphens. A note can contain up to 512 KiB. If another writer changes it before saving, reopen the note to review the newer version. The editor lists up to 1,024 names.
- On Linux the default note directory is `~/exocore/exoflow/memory/`. Android uses the corresponding directory under the private Ubuntu home. Saving a note does not send a prompt.

| Runtime | Devices | Pairing |
| --- | --- | --- |
| ![Local runtime controls](runtime.webp) | ![Device list](devices.webp) | ![Manual pairing form](add-device.webp) |

[Memory](memory.webp) · [Saved note](saved-note.webp) · [Drawer](menu-2027.webp) · [Restored session](restored.webp) · [Wide conversation](wide-read.webp)

The same session was captured at [360](360.webp), [390](390.webp), [768](768.webp), [1024](1024.webp) and [1440](1440.webp) pixels and in [landscape](landscape.webp).

## Reproduce the checks

Run from the repository root with a prepared ARM64 guest in `target/guest`. The Linux GUI test needs Xvfb, xdotool, Mesa, FFmpeg, OpenSSL, Python 3 and free loopback port 3210.

```sh
export CARGO_TARGET_DIR="$PWD/target"
export EXOFLOW_GUEST_DIR="$PWD/target/guest"
export EXOFLOW_TEST_TUI="$PWD/target/release/exoflow-tui"
scripts/build.sh both linux
cargo fmt --manifest-path exoflow-app/Cargo.toml --all -- --check
cargo check --manifest-path exoflow-app/Cargo.toml --locked
cargo clippy --manifest-path exoflow-app/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path exoflow-app/Cargo.toml --release --locked -- --include-ignored
python3 -B exoflow-app/tests/native_gui.py target/release/exoflow-app target/screens --default-ui --ui-tour
```

The captures come from the Linux application under Xvfb using software rendering, a temporary test profile and an isolated workspace. The UI test uses a scripted HTTPS provider and a real TUI file read. The pairing test uses a separate live TUI on loopback with an ephemeral test certificate. It checks rejection of an untrusted certificate, a session fetch, a prompt proposal and revocation.

## Sunset test build 4007

The Linux GUI tour used both executables extracted from the combined DEB. It selected each of the four models and checked the persisted routing ID without initiating inference. The test saved a memory, changed syntax, checked plugin navigation, read a new file with a scripted provider and exercised expansion, resizing and reconnecting without replay. The highlighted JavaScript example in the screenshot is a test response. The file read used the local TUI.

| Measurement | Observed |
| --- | ---: |
| Linux app executable | 16,609,168 bytes |
| Linux TUI executable | 15,769,848 bytes |
| Windows portable ZIP | 17,139,490 bytes |
| Combined DEB | 10,558,440 bytes |
| ARM64 debug APK | 45,926,025 bytes |
| Window mapped / TUI ready | 713 / 741 ms |
| App idle RSS / high water mark | 119,340 / 124,652 KiB |
| TUI idle RSS / high water mark | 9,860 / 14,688 KiB |
| Idle CPU over three seconds, one core | 2.33% app, 0.33% TUI |

These figures are one Linux software-rendered test run while other builds were running. The idle sample used the default theme. The read test deliberately pauses its mock provider to capture the activity state, so its elapsed time includes that pause.

The Windows x86-64 portable ZIP passed import, checksum, archive and PE icon resource checks on Linux. Native Windows execution is still pending.

The APK used the same debug signing certificate as 4006. Its launcher image, signature, alignment, 723 Ubuntu ELF mappings and 2,760 guest filesystem entries passed verification. The authenticated session test passed with the ARM64 TUI extracted from the APK under QEMU. This checks the guest runtime on Linux. No physical Android device was available for launcher, notification, installation, touch or clipboard checks. Keep the local debug APK private because it contains a test provider origin.

## Earlier package baseline (4005)

| Package | Bytes | Checks |
| --- | ---: | --- |
| Android ARM64 debug 4005 | 45,819,529 | Package signature matches the previous local debug signer. The verifier checked 723 ELF mappings and 2,760 Ubuntu entries. The packaged Bash and local TUI ran under QEMU on Linux. |
| Linux x86-64 combined DEB | 10,385,160 | The GUI test uses the two executables extracted from this DEB. |
| Windows x86-64 portable ZIP | 16,947,512 | Cross-compiled both executables, checked imports and verified ZIP contents. |

The local debug APK contains the configured private test provider address. Keep it private. Android offers explicit Paste controls for the pairing token and certificate. Physical Android installation, touch input, clipboard, background service behavior, Windows execution and pairing over a separate device network remain unverified.

## Linux test results

The GUI tour passed with both executables from the combined DEB. It exercised onboarding, Stop and Start, appearance switching, note creation and file contents, syntax preview before saving, direct plugin tab navigation, tool expansion through resize, and reattachment without replay. The note named **Team Notes** was saved as `memory/team-notes.md`. The restarted app displayed the 2027 style.

| Measurement | App | TUI |
| --- | ---: | ---: |
| First window or listener ready | 167.4 ms | 169.0 ms |
| Idle resident memory | 121,176 KiB | 9,844 KiB |
| Peak resident memory through file read | 124,320 KiB | 14,608 KiB |
| Idle CPU over three seconds, share of one core | 0.33% | 0.00% |

These measurements describe one Linux software-rendered run. The test paused the scripted provider to capture Kitsu thinking. The 1,500.1 ms from submission to saved file read includes that pause.
