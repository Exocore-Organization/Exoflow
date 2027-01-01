# ExoFlow app interface · January 2027

The five supplied phone screenshots guided the layout. The native Rust client keeps ExoFlow’s Kitsu artwork, its existing themes and the authenticated connection to the separate TUI. No third-party implementation, account system, cloud mascot or audio controls were imported. The client still delegates all provider and tool requests to the terminal.

## Try it

- Start `exoflow-app` from your project folder. On Android, complete the existing Ubuntu and TUI setup first. [Runtime instructions](../SPLIT_RUNTIME.md)
- Tap a suggestion to add it to the draft. Edit the text before sending. Tap Kitsu for the existing heart animation.
- Tap the model name for quick switching, More models, Subagents, Reasoning effort and Mode. Select Mode to switch between Agent and Plan. The displayed names can contain spaces while the request carries the exact registered ID.
- Tap the ring to inspect current token usage and the approximate context percentage. Usage details and Context open the corresponding TUI commands. The client receives no historical prices or daily usage series.
- Open the folder to manage the workspace and attach files. The composer also has options, attachments, send, queue and stop controls.
- Open the menu for previous conversations, search, New chat and Settings. The settings search stays at the bottom. Open Appearance for theme, accent, text, syntax, Kitsu and tool preferences.

## Rendered captures

These WebP files show the real Linux application in Xvfb with Mesa software rendering, using a temporary account and workspace. Phone-sized windows exercise responsive layout. They do not test Android input, the keyboard, system bars or notification behavior.

| Previous home | Updated home | Model menu |
| --- | --- | --- |
| ![Previous home](../split/390.webp) | ![Home with Kitsu](390.webp) | ![Model picker](picker.webp) |

| Chats | Usage | Settings |
| --- | --- | --- |
| ![Chat drawer](drawer.webp) | ![Token usage](usage.webp) | ![Settings](settings.webp) |

More captures include [appearance](appearance.webp), [expanded file read](details.webp), [360](360.webp), [768](768.webp), [1024](1024.webp), [1440](1440.webp) and [landscape](landscape.webp).

## Reproduction

From the repository root, use a free local port 3210. The Ubuntu install test needs the prepared guest payload. The GUI test requires Xvfb, xdotool, Mesa, OpenSSL and FFmpeg.

```sh
export CARGO_TARGET_DIR="$PWD/target"
scripts/build.sh both linux
cargo fmt --manifest-path exoflow-app/Cargo.toml --all -- --check
cargo check --manifest-path exoflow-app/Cargo.toml --locked
cargo clippy --manifest-path exoflow-app/Cargo.toml --locked --all-targets -- -D warnings
EXOFLOW_GUEST_DIR="$PWD/target/guest" cargo test --manifest-path exoflow-app/Cargo.toml --release --locked -- --include-ignored
python3 -B exoflow-app/tests/native_gui.py target/release/exoflow-app /tmp/exoflow-captures --default-ui
```

The test uses a local HTTPS fixture for model replies. It checks a real file read, provider request count, draft retention across resizing, inline tool disclosure, stop, restart and restoration. The navigation tests check model IDs, mode selection, usage values and settings filtering.

One Linux run mapped the window in 113.5 ms and started the loopback listener in 115.1 ms. The scripted file task was saved after 131.8 ms. Idle RSS was 121,836 KiB for the GUI and 9,540 KiB for the TUI. Recorded high-water marks reached 145,136 and 14,492 KiB respectively after resizing and inspecting the result. The release GUI changed from 14,375,520 to 14,191,280 bytes. These measurements apply only to the desktop test environment.

The local Android ARM64 debug package uses version code 4004 and the previous local debug signing identity. The packaged guest passed an authenticated TUI round trip under Linux user-mode QEMU. Windows verification covered cross-compilation and archive checks. Physical Android and Windows GUI testing remain open.
