# Android and Termux follow-up

> This page covers only a separately installed terminal. For the Android application with its own Ubuntu environment, see [Android setup](ANDROID_NATIVE.md).

This checklist covers the terminal client in Termux. See [the native APK guide](ANDROID_NATIVE.md) for the separate Android app, its private profile and pending device checks. Do not publish an Android release based on the cross-build alone.

## Evidence before deferral

The Rust CLI linked against the Android API 24 toolchain for both ARM targets. The last recorded artifacts before deferral were 11,667,496 bytes for aarch64-linux-android and 7,395,640 bytes for armv7-linux-androideabi. These measurements apply to that revision only. No device or emulator run was verified.

## Resume by phase

- [ ] **Phases 1–5** Check narrow Termux layouts, Unicode width, syntax contrast, theme fallbacks, reduced motion, keyboard resize and touch selection during streaming. Compare to supplied media if accessible.
- [ ] **Phase 9** Compare [tool history](CONVERSATION.md) at 32 and 40 columns on physical Termux. Tap the far edge of a group and a child, then drag to scroll while output streams. Verify no toggle on release after a drag, no rerun after a tap and no stale target after the keyboard opens. If SGR events are unavailable, use Ctrl+O, Tab, Enter and Esc. Check native selection with `/copy` and with mouse capture disabled.
- [ ] **Phase 6** Use a disposable Android profile. Test first run and username recovery with `--convo`. Run `--storage` before and after granting access via `--setup-storage`. Verify the exact shared path `/storage/emulated/0/exocore/exoFlow/` and private fallback. Test new prompts after a grant, revocation, regrant and recovery of a damaged prompt file.
- [ ] **Phase 6** Verify export, checkpoints, memory, task persistence, previous prompt editing and session continuity after reinstall where supported. If shared storage was unavailable during reset, address the risk of older shared sessions reappearing. Never test reset against a user's actual data.
- [ ] **Phases 8–17** Check tool timeouts, cancellation, provider streaming, stdio and HTTP MCP, editor detection and preview access within Android app boundaries.
- [ ] **Phases 18–26** Verify process cancellation, pause on focus loss, bounded output and performance under memory pressure.
- [ ] **Phases 27–30** Rebuild from the selected revision. Measure startup, CPU, RAM, latency and sizes on the tested devices. Inspect shared files for authentication secrets with disposable credentials. Save terminal captures and record the device, Android version and Termux build.

See [storage](STORAGE.md) and [development progress](EXOFLOW_DEVELOPMENT.md).
