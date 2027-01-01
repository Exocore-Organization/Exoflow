# Split runtime verification

The public preview uses the same Rust clients and TUI as the local test build. Its Android APK was rebuilt without the private provider origin. Use `/models` to configure a provider. The standard Linux and Windows builds also omit the private provider configuration.

## Public preview

The public APK passed signing, alignment, archive integrity, Ubuntu staging, cancellation, repair and the offline ARM64 QEMU session test. It includes 2,759 image entries and 723 guest ELF mappings. Its size is 44,541,507 bytes and SHA-256 is `278846b69197f01b6d398282629716a92bbceb2458328a77b06917e7a72ba02a`. The private test results below apply to the separately configured setup. The two APKs have the same debug application ID. Use one variant per device profile.

## What passed

| Area | Evidence |
| --- | --- |
| Source checks | Rust formatting and Cargo check across the three manifests. Clippy on all Linux targets, plus the ARM64 Android library. One redundant borrow was corrected and the affected Clippy check passed again. |
| Linux release tests | 98 SDK, 243 terminal, 8 updater, 4 app and 1 transport unit test passed. Seven optional TUI workspace tests for local servers, environment-specific tasks, live metadata and benchmarking were skipped. |
| Real app connection | The GUI started its sibling, and a second run attached to an independently launched TUI. The test verified one IPv4 loopback listener, explicit Stop, persistence of the auto-start preference, restart, shutdown of the idle owned process and continued operation of an independently owned process. |
| GUI interactions | The combined DEB and separate GUI + TUI DEBs both passed the isolated Xvfb test. It used real window input, a local TLS model fixture, a generated workspace file and a real file tool. The provider received the file contents once. The test expanded and collapsed tool details, resized the window, preserved drafts, then restored the session without replay. |
| Terminal integration | The TUI-only and combined DEB tests passed profile import, credential exclusion, idempotence, rollback, separate authenticated host proposal, permission review, pause, tool resume and revocation. DEBs were extracted to a temporary directory, without changing the system package database. |
| Authenticated guest | The stdin bootstrap test passed on Linux x86-64, Ubuntu 24.04.3 x86-64 under host PRoot and Ubuntu ARM64 under QEMU. It covered an incorrect key, onboarding, workspace escape rejection, help, reconnect, new chat and shutdown with another connection open. |
| Ubuntu staging | Insufficient space, cancellation and intentionally damaged payloads were rejected. The complete prepared image verified, a second installation retained a workspace file, the managed guest link resolved to the packaged TUI location and the numeric DNS filter passed. |
| APK | SDK 36, minimum API 28, arm64-v8a, separate debug identity, launch activity, foreground service, native entry points, APK alignment and signing checked. Hashes and placement checked for 2,760 image entries including 723 Ubuntu ELF mappings. Tampered APK, missing release key, wrong ABI and invalid version code rejected. |
| ARM64 payload | The packaged Ubuntu loader, env, Bash 5.2.21 and TUI ran under Linux QEMU user mode. The local test origin yielded the nine expected model entries and default DeepSeek selection. The catalog comes from the SDK. These checks do not prove nine live models are available. |
| Live provider | Both the Linux CLI and the ARM64 CLI from the APK returned a text reply to `Hello` through the configured DeepSeek free model. The ARM64 check used the packaged Ubuntu trust bundle and Linux host networking. Live agent tools on a phone remain unverified. |
| Live tool round trip | A disposable file with random contents was read by the ARM64 TUI via the authenticated local protocol under QEMU. The live DeepSeek reply included the file value, which was absent from the prompt. Exactly one successful tool result contained it. The test took 19.21 seconds including guest startup, onboarding and shutdown. No permission grant was automated. |

The APK hash for this private test build is `c44f735f00a9555df1a65db3c18b0856a03e77572f7f0daaa36ac7fb9a63f564`. The test server origin is readable inside the debug APK. It contains no desktop sessions or user API keys. Keep it private.

All three Windows x86-64 profiles cross-compiled. The ZIP integrity, checksums, binaries, GUI and console subsystems and imported DLLs passed static checks. These are unsigned portable files. The checks did not start Windows or test Windows UI input.

## Measurements

Timing and memory were captured on the Linux build laptop during compilation work, before the final desktop-only launcher cleanup. The final DEBs were unpacked again and their binaries matched the release executables byte for byte. Timing varies with load. The GUI used software OpenGL under Xvfb. RSS values come from the individual processes and may count shared pages twice. They are not phone RAM estimates.

| Metric | Combined DEB run | Separate package run |
| --- | ---: | ---: |
| Standalone TUI median startup, three PTYs | 11.265 ms | 8.680 ms |
| Standalone TUI median idle RSS | 10,144 KiB | 10,024 KiB |
| Standalone TUI slash output | 1.043 ms | 0.216 ms |
| GUI window mapped | 325.5 ms | 174.5 ms |
| Host observed listening | 333.9 ms | 176.1 ms |
| GUI idle RSS | 127,356 KiB | 127,164 KiB |
| Backend idle RSS | 9,832 KiB | 9,804 KiB |
| GUI sampled peak | 150,304 KiB | 150,012 KiB |
| Backend sampled peak | 14,368 KiB | 13,992 KiB |
| Prompt to saved loopback file result | 583.6 ms | 133.9 ms |

After desktop cleanup, the final Linux client also passed the same GUI integration test. In that run the window mapped in 172.3 ms, the backend was observed at 173.8 ms and the file result was saved in 124.2 ms. Idle RSS was 127,400 KiB for the GUI and 9,780 KiB for the backend. Peak RSS was 131,876 KiB and 14,588 KiB respectively.

Neither process accumulated a measurable CPU tick in the three-second idle samples. This is a short sampling interval. The loopback task includes the provider fixture, reading a temporary file and persisting the response. It is not an Internet streaming latency benchmark.

| Artifact | Bytes |
| --- | ---: |
| Linux x86-64 terminal | 15,759,064 |
| Linux x86-64 client | 14,375,520 |
| Combined Linux DEB | 9,739,860 |
| Windows x86-64 terminal | 18,581,504 |
| Windows x86-64 client | 16,997,376 |
| Windows combined portable ZIP | 15,523,453 |
| Ubuntu ARM64 terminal | 13,742,000 |
| ARM64 debug APK including Ubuntu | 44,541,577 |

## Rendered evidence

All captures below are real Linux application windows from the extracted combined DEB. Narrow windows exercise responsive layout. They are not Android screenshots.

[Onboarding](split/onboarding.webp) · [Runtime connected](split/runtime.webp) · [Stopped](split/stopped.webp) · [Restored session](split/restored.webp)

[360](split/360.webp) · [390](split/390.webp) · [768](split/768.webp) · [1024](split/1024.webp) · [1440](split/1440.webp) · [844 × 390 landscape](split/landscape.webp)

![File inspection on a narrow desktop window](split/details-narrow.webp)

![Wide desktop workspace and conversation](split/wide-read.webp)

## Remaining checks

ADB listed no device or emulator. The full process tree on a physical phone, notification actions, OEM tracing restrictions, keyboard behavior, networking and battery management require [on-device testing](ANDROID_NATIVE.md). The reference app's legacy target override is not used. The Linux PRoot and ARM64 QEMU tests are separate. They do not establish that Android can start PRoot on a particular kernel. Windows execution and installation also require a Windows machine. The setup and source separation are described in the [runtime guide](SPLIT_RUNTIME.md).
