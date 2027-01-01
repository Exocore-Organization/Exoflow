# ExoFlow Agent development

## Separate app and TUI after 8089604

The [split runtime report](SPLIT_RUNTIME.md) supersedes the combined process design below.

| Phase | Changes | Checks |
| --- | --- | --- |
| Local backend | `exoflow-tui/src/terminal/runtime/`, `runtime.rs`, `exoflow-link/` | Authenticated state, reconnect, permission routing, bounded views, wrong key and stop |
| Native client | `exoflow-app/src/lib.rs`, `src/native/` | Process ownership, file read, GUI resize and session restoration |
| Android | `src/native_android.rs`, `src/ubuntu.rs`, Android bridge and image preparation | App-private Ubuntu Base, separate GNU TUI and first-launch verification. Physical testing pending |
| Packages | `scripts/` and `exoflow-app/scripts/` | See the report for measured builds and limitations |

## Historical native migration after a058c9f

The [migration report and evidence](NATIVE_MIGRATION.md) supersede the older terminal-only platform status. The original Flutter application remains in its own directory. The local pre-migration branch is `checkpoint/pre-native-a058c9f`.

| Phase | Implementation and files | Validation and open work |
| --- | --- | --- |
| 1. Inventory | Flutter widget and storage audit, Rust TUI baseline, ExoMotion and [Android reference](../android-runtime-reference.md) | Recorded source inventories and five Flutter reference sizes. The original Flutter directory still matches the checkpoint. |
| 2. Shared core | `src/lib.rs`, `terminal/{mod,chat,shared,session}.rs`, `src/migration.rs` | Real attached GUI and terminal, one writer, remote pause and resume, idempotent preference import and rollback tested. Other views refresh completed turns. |
| 3. Native GUI | `src/terminal/native/`, `src/app.rs`, `assets/` | Native Linux windows at 360, 390, 768, 1024, 1440 and landscape. The first landscape capture showed a shortcut overlap. Short layouts now use compact cards. Physical-device parity and accessibility remain open. |
| 4. Android | `src/native_android.rs`, `packaging/android/`, SDK platform guards and in-process search | ARM64 debug packaging, signature and tamper checks. Device runtime, keyboard, service and release identity still need validation. |
| 5. Pairing and lifecycle | `terminal/remote.rs`, `native/peer.rs`, `providers/vault/`, `scripts/remote-identity.sh` | TLS, duplicate rejection, encrypted reconnect, approval, file access and revocation tested on loopback. See [pairing](PAIRING.md) and [keyring](KEYRING.md). |
| 6. Updates | `crates/exoflow-updater`, `scripts/update-*.sh` | Offline integrity, interrupted download and skipped-version tests. See [release procedure](UPDATES.md) for key requirements and outstanding installer checks. |
| 7. Packaging and QA | `scripts/build.sh`, `scripts/package.sh`, `scripts/android.sh`, `tests/native_*.py` | [Build instructions, measurements and unverified cases](NATIVE_MIGRATION.md). No release publication. |

## Earlier terminal development

Exocore Organization · Rust workspace · baseline 0fee8c9

[Development report](EXOFLOW_DEVELOPMENT_REPORT.md) · [Commands and shortcuts](COMMANDS.md) · [Deferred Android checklist](ANDROID.md)

## Initial audit and measurement

Read all 34 Rust files (21,446 lines) in the app and SDK, the manifests, fixtures, resources, and historical migration notes. Scanned the related Rust workspaces (68 ExoLlmAI files and 196 ExoMotion files), then inspected their integration paths. The related workspaces are read-only. ExoLlmAI has local changes. The older migration notes describe a different provider set and test count.

The app owns the TTY, settings, history, and agent loop. The SDK owns network IO, tools and stdio MCP. Chat currently waits for EOF before forwarding prose to the TUI. A user message unmounts the entire home view. The SDK formats results as bordered text before the app tries to infer failure and working directory. The app counts only total usage. Reset recursively deletes a configured directory. The test for reset changes a process-wide environment variable. Use an isolated home and temp directory for checks.

ExoLlmAI core/src/config.rs and server/src/routes.rs expose port 20087, /v1/models and /v1/chat/completions. The advertised 00-auto-fusion route filters tool and vision capabilities, orders eligible providers and applies cooldowns and fallback. The separate router strategy types do not establish a client-facing effort control. ExoMotion app/src/server.rs advertises exomotion-local, MCP 2025-03-26, port 20343 (20344 Android debug), tool discovery, skills, native layer/effect commands, timeline review and PNG previews. Neither local service responded here. The sandbox forbids socket binding. No installed ExoMotion executable was found.

Linux x86_64, Rust 1.100.1. Three fresh PTYs at 100×32, isolated returning user, TrueColor. Startup to first output burst including a 3 ms quiet period, input to first output byte for slash, memory at end of one idle second from /proc, CPU ticks over that second. Baseline medians were 7.42 ms startup, 0.431 ms input, 7,616 KiB RSS and sampled high water, 0 CPU ticks. Release was 17,067,008 bytes. Streaming latency unavailable. No cross-platform runtime claims. Cargo check and release passed. Format check failed, Clippy reported nine distinct warnings. 87 app and 13 SDK tests passed, two TCP fixture binds returned EPERM. Cargo tree shows transitive duplicates including syn. cargo-bloat and cargo-llvm-lines unavailable.

All 23 image and two video URLs failed DNS locally and were inaccessible through the web reader. No frames or visual comparisons were obtained. Use written requirements and actual terminal captures until originals are available.

## Roadmap

Phase | Objective | Existing implementation | Problem | Proposed change | Files | Verification | Status
---|---|---|---|---|---|---|---
0 | Audit | Workspace, migration ledgers | Stale measurements | Inspect contracts and benchmark | docs/new | Isolated checks, PTY | Local audit complete, media blocked
1 | UI engine | Ratatui monolith | Lost header, repeated geometry | Shared surfaces and responsive dashboard | src/ui, terminal/render | Narrow and wide snapshots | Shared dashboard and menu primitives, legacy card paths remain
2 | Fox | Static sprite | Fixed artwork | Scalable half-block mascot and states | ui/mascot | Width and motion tests | Implemented, physical device check pending
3 | Theme | RGB literals | Inconsistent fallback | Central tokens and palette conversion | ui/theme, settings | Color capability tests | Implemented, host tested
4 | Motion | One-second timer | No operation feedback | Focus-aware shimmer with adaptive ticks | ui/animation, ui/rgb | Static and active frames | Implemented, video unavailable
5 | Input | Raw mouse capture | Copy conflicts | Selection mode and modal routing | terminal/mod | Keys, PTY resize | Host implemented, touch unverified
6 | Storage | Global JSON | Destructive reset, legacy state | Scoped roots, atomic sessions, checkpoints | config, session, cli | Invalid names, reset isolation | Linux restore and reset verified, Android builds and migration fixtures passed, OS runtime checks pending
7 | Commands | Static spec and dispatch | Fragmented navigation | Shared menus and fuzzy filtering | terminal/mod | Alias and dispatch tests | Registry implemented, additional handlers tracked below
8 | SDK | Text tool cards | Fragile status parsing | Typed outcomes, bounded execution | SDK tools, chat | Failure and cancellation | Core tools verified, parallel execution limited to workers
9 | Output | Nested borders | Layout reparsing | Flat events and diff rendering | render, ui/diff | Narrow, wide and Unicode | Cards, diff and scrolling tested, artifact inspection uses the local file
10 | Providers | OpenAI and endpoint | Buffering, incompatible schemas | Protocol transforms and SSE | SDK providers, api | Wire fixtures and cancellation | Streaming core, live checks open
11 | ExoLlmAI | Legacy model source | Discovery stopped on 401 | v1 catalog, Fusion and masked login | SDK providers, terminal/exo_login, model picker | HTTP fixtures and terminal tests | Offline checks passed, live server unverified
12 | Private models | Embedded public URL | Distribution leak | Runtime private configuration | resources, config, gateway | Binary scan and public build | Public build verified, live provider blocked
13 | Usage | Total only | Lost usage-only frames | Account by category and source | token, events | Usage fixtures | Reported totals and labeled estimates
14 | Questions | Picker | Empty choices block text | Structured, cancellable answers | chat, picker | Multi and free form | Structured flow tested
15 | Plugins | Separate commands | Eager loading | Scoped registry with approved installs | plugins, mcp | Mention and consent | Local catalog and transports, HTTP live test open
16 | Startup | Per-turn connects | Slow servers block | Timed discovery, cached status | plugins | Offline and retry | Startup and retry tested
17 | ExoMotion | External editor | No integration | Optional HTTP MCP | plugins, mcp | Disposable edit and preview | Real stdio edit verified, HTTP and DeepSeek open
18 | Processes | Foreground shell | No supervision | Managed bounded jobs | terminal/jobs | Output, exit, cancellation | Managed jobs and cancellation verified on Linux
19 | Workers | Fixed team | Duplicate work and global delay | Adaptive allocation and coordination | subagents, gateway | Conflicts, retries | Worker inspection and access coordination tested, live quota behavior pending
20 | Side chat | One transcript | Context pollution | Separate read-only turn | terminal | Isolation and escape | Isolated text chat and cancellation verified with fixtures
21 | Productivity | CLI plan | No mode switch | Modes, goals, mentions, IDE and diff | terminal | Command behavior | Goals, modes, mentions and diff tested, external IDE unverified
22 | Effort | Thinking flag | Unverified levels | Explicit provider capabilities or profile | prompts, providers | Wire and prompt tests | Configured levels and prompt profiles tested
23 | Context | Byte clipping | Orphaned tools | Budget complete turns and checkpoints | context, chat | Pair integrity and failure | Checkpoint and budget tests passed, live summaries pending
24 | Tasks | Queue only | No persisted status | Session task graph | terminal/tasks | Restore and dependencies | Dependency graph and branch restoration tested in a PTY
25 | Recommendations | None | Unwanted schemas | Relevant opt-in suggestions | plugins | Rejection persistence | Local recommendations and dismissal tested
26 | Health | No sampling | Unbounded queues and redraws | Process metrics and backpressure | performance | Idle and stress | Metrics and backpressure tested, long stress run pending
27 | Release | Default optimized | No profile comparison | Measure optimized variants | Cargo.toml | Size and latency | Linux and two Android releases measured, Windows open
28 | Security | Boolean access | Broad authority | Bound paths, secret filtering and approvals | tools, settings | Denial tests | Permission policy, session trust and SDK checks tested, see limitations
29 | QA | Unit tests | TCP fixtures need sockets | Deterministic fixtures and PTYs | tests | Workspace and targets | Linux suites, ExoMotion stdio and Android builds verified, live and platform checks pending
30 | Polish | Inconsistent labels | Stale guidance | Review snapshots and report | docs/new, ui | Final matrix | Terminal captures and release review recorded, reference media unavailable

## Implementation record

Paths below are relative to the repository. Each entry supersedes the corresponding initial roadmap status. No live service or hardware result is inferred from a fixture.

### Phase 1 · Responsive dashboard and shared surfaces

Added `src/ui/{box,dashboard,mod}.rs`, routed terminal borders and persistent conversation header through shared components, and added grapheme segmentation. Normalized baseline rustfmt drift across the workspace. Format, workspace check, Clippy (warnings), 102 isolated tests and Linux release passed. Two socket tests excluded after the Phase 0 bind failure. Release 17,092,096 B. Tab actions, general menu interactions and expandable transcripts remain tracked under phases 7, 9, 19 and 24.

### Phase 2 · Native fox

Replaced the TUI’s ANSI sprite parser with cached native cell art in `src/ui/mascot.rs`. `/settings mascot hd|standard|compact|minimal|off` limits the size and `/settings reducedMotion on` disables the active blink. Seven expressions track focus, waiting, streaming and result state. Retained Alt+1…8. Half-block cells allow two color samples per row, Braille only one foreground per cell. [Kitty graphics](https://sw.kovidgoyal.net/kitty/graphics-protocol/) would require extra image lifecycle handling. The renderer needs no image protocol. Workspace checks, Clippy with warnings, release and 103 isolated tests passed with the two known socket filters. Device rendering and the reference recording remain unverified.

### Phase 3 · Exocore color system

Updated SDK `terminal_theme.rs`, `src/ui/theme.rs`, settings, picker and renderer. New profiles default to Exocore, existing themes persist. In settings.json use `"customThemes":{"fern":{"accent":"#22dd88","highlight":"#aaffcc"}}`, then `/theme fern`. Keys include accent, highlight, success, warning, error, text, muted, border, user, background and surface. Use lowercase names. Frame conversion supports truecolor, 256 and 16 colors and [NO_COLOR](https://no-color.org/). Raised muted contrast. 105 tests passed, two socket tests filtered, format/check/Clippy with warnings/release passed. Linux binary 17,106,040 B.

### Phase 4 · Motion and real activity

Added `src/ui/{animation,rgb}.rs`, wired into `terminal/mod.rs`, `terminal/render.rs` and settings. Integer interpolation, periodic sweep, fade, pulse and indeterminate glyph use elapsed time. Terminal diff updates are timer-driven only while active and focused, with no timer for idle or selected text. `/settings animationSpeed 100` accepts 25–300 percent. Reduced motion retains the elapsed clock. 107 tests passed, two socket tests filtered, format/check/Clippy with warnings/release passed. No visual comparison to inaccessible recording.

### Phase 5 · Terminal input and viewport verification

In `src/terminal/{mod,render,snapshots}.rs`, `/copy` releases mouse capture and freezes the screen while still receiving agent events. Enter, Esc, Ctrl+C or resize resume. Permission arrows navigate and Enter confirms, with denial selected initially. Ctrl+C closes modals. Queue edits retain their index. Questions accept custom text with no options. The new command initially changed `/c` dispatch. Restored `/chat` priority. Captured [desktop](desktop.png) and [mobile](mobile.png) from Ratatui TestBackend cells, fixed clipped model and hint, verified again at 100×32, 38×26, 20×9, 1×1 and 80×24. Linux checks, Clippy with warnings, release and 109 tests passed with two filtered socket tests. Last footer adjustment retested in debug. Real Android selection, clipboard and colors remain unverified.

### Phase 6 · Conversations and reset

Changed SDK config, CLI, settings, terminal state, session and rendering. Migrate known records from legacy user roots, keep originals, stop legacy reads after reset. The initial XDG and private Android defaults have since changed. See [storage and migration](STORAGE.md) for current paths. Reset asks on every invocation, defaults to Cancel, cancels the active turn, waits for it, removes known app state and exits. External projects, prior source folders and unrecognized files remain in place. Current reset does not remove unclassified memory files under a custom root. `/settings retentionDays 0` keeps all conversations. Positive days expire inactive v1 sessions at startup. `/search`, `/rename`, `/checkpoint`, `/restore <id>`, `/export` and `--convo [ID]` are live. `tests/terminal_pty.py target/release/exoflow` passed in disposable state including migration, username recovery, mouse release and reacquisition, checkpoint, export, reset and relaunch. 111 tests passed with two filtered socket tests, workspace checks and release passed with Clippy warnings. Linux binary 17,096,744 bytes.

### Phase 7 · Command browser and diagnostics

Added `src/terminal/commands.rs` and `performance.rs`. Ctrl+P and `/help` search names, aliases, categories and descriptions. Slash prefixes retain exact routing. `/status`, `/usage`, `/health` and `/doctor` use observed data and label unavailable values. Shift+Tab and `/mode` toggle Plan and Agent modes while idle. `--plan` is respected in interactive sessions. Worker counters use a drop guard. 113 tests passed, two socket filters. Linux format, check, Clippy with warnings, release, PTY and Android ARM64 compile check passed. Later command implementations remain open.

### Phase 8 · Typed SDK outcomes and scoped file operations

Added `tools/protocol.rs` with serializable reports, schema checks, elapsed time, exit codes, artifact pointers and capped previews. Changed built-ins, chat, worker dispatch, session cleanup and the Unix process dependency. Shell output cannot change the workspace or forge exit status. Unix timeouts stop the managed process group. Workspace paths reject parent traversal, symlinks and common credential names. Added exact single-match editing and atomic replacement, bounded identical calls, and stopped interpreting malformed JSON as an empty tool request. 117 tests passed with two socket filters. Clippy with warnings and checks passed. The first release attempt exited 143. Retry succeeded at 17,136,024 B. Existing per-pipe capture has a hard cap before artifact storage. Full capture, isolated parallel scheduling, general patches and Windows process-tree checks remain open.

### Phase 9 · Tool previews and Git inspection

Added `ui/diff.rs` and `terminal/changes.rs`. New output is borderless, with elapsed time, exit, syntax, explicit +/- markers and Ctrl+O expansion. Existing bordered history remains compatible. Bounded LCS previews now detect changes beyond line 60. `/diff` lists Git changes and opens a file with Enter. Limits are 500 entries and 512 KiB per Git operation. Unreadable or sensitive names are omitted. Binary diffs, huge files and full artifact paging need additional work. Workspace checks and 121 tests passed with two socket filters. The release retry succeeded after interruption.

### Phase 10 · Provider protocols and stream safety

Added SDK providers, gateway registration, settings, chat, events and model browser integration. [Provider guide](PROVIDERS.md) lists contracts and official references. Tests cover outbound messages, tool conversion, partial arguments, disconnects, CRLF, split UTF-8, cumulative usage and final usage-only events. The terminal streams plain prefixes and holds possible control markup for parsing. Legacy endpoint mode and custom Exocore chat compatibility are separate. Format, workspace check, Clippy with warnings, 126 tests and release passed, plus two further usage tests in the seven-test provider suite. Linux release 17,366,936 B. Two socket fixtures remain blocked. Live authentication, quota and streaming latency unknown.

### Phase 11 · ExoLlmAI v1

Added SDK `providers/exollmai.rs`, terminal provider flow, catalog events and rendering. Discovery is cancellable, with a 6 s timeout, 1 MiB cap and explicit credential reference. Local mode uses port 20087 without launching or exposing a server. Advertised Fusion and tool filtering tested against a v1 fixture. Format, check, Clippy with warnings and 129 tests passed, two socket tests filtered. Verified by subsequent release builds. No live instance reached.

### Phase 12 · Private catalogs and output controls

Moved private endpoint definitions and routing into ignored runtime catalogs. Removed legacy files from the index while preserving both originals locally. The SDK checks generated JSON calls against the current schema. Public startup directs users to /models. Session logs record byte counts instead of prompt content. See [provider setup](PROVIDERS.md).

Changed SDK api, config and gateway, terminal chat, model picker, logger, settings, manifests and ignore rules. Fixed an undeclared schema reference found by cargo check. Replaced the socket-dependent fixture transport with an in-memory request recorder that exercises streaming and fallback. All 131 tests passed both with and without the catalog. Format, check, Clippy with warnings, and release passed. A separate index-only checkout built a 17,451,744 byte Linux executable. Neither the index nor the release matched the private hostname or routing marker. Historical Git objects are unchanged. Live provider responses remain unverified.

### Phase 13 · Per-request usage and persisted totals

Added SDK usage.rs and wired the main and worker streams through one request meter each. The terminal tracks the current app session separately from the saved conversation, keeps token totals on restore and checkpoint, and displays cached and reasoning subsets only when known. The dashboard and /usage mark estimates. Tool schemas, arguments and results are included in an approximate tool traffic figure. No account quota is inferred. The fallback uses serialized bytes divided by four, a heuristic awaiting compatible provider tokenizers. Totals cover completed requests. Unreported charges for interrupted requests are unknown.

Formatting, check, Clippy with warnings, 134 workspace tests and Linux release passed. Regression cases cover cumulative events, cache writes and reads, hidden reasoning token counts and mixed estimates.

### Phase 14 · Structured interaction

New SDK questions module and ask_question schema, terminal events, chat handler, picker and tests. One to six related questions support descriptions, recommended options, custom text, multi-select arrays and yes/no booleans. Enter submits. Esc or Ctrl+C closes the interaction and stops the turn. Queued composer text is preserved. Repeated prompts reuse the earlier answer within the turn. Plan mode validates the question before allowing it. A test caught an overly broad initial exception for malformed requests.

Format, check, Clippy with warnings, 137 tests and Linux release passed (17,528,736 bytes). Verified Unicode input, commas in multi-select items, conservative confirmations, invalid options and cancellation. Live provider interaction remains untested.

### Phase 15 · Local plugin marketplace and MCP

Added [plugin documentation](PLUGINS.md). The SDK now supports Streamable HTTP alongside stdio. The terminal scopes tool catalogs and skill text to explicit mentions. Replaced hardcoded package launch suggestions with an operator-managed local catalog, review step, updates and uninstall. Explicit MCP approvals apply even with automatic local tool approval. Restricted inherited stdio environment and bounded list, call and close waits.

Changed SDK mcp, HTTP and provider stream helpers, prompts, terminal plugin browser, chat and rendering. Format, check, Clippy with warnings, 141 tests and Linux release passed (17,564,112 bytes). Covered RPC ID filtering, unsafe catalog entries, exact mentions and cancellation. No live HTTP server verified. Remote marketplace sync, full skill bundles and HTTP authentication remain open.

### Storage revision · Linux, Android and Windows

Linux now defaults to ~/exocore/exoflow. Android probes /storage/emulated/0/exocore/exoFlow and falls back to its private root. Windows uses LocalAppData. See [storage and migration](STORAGE.md). The SDK, sessions, prompts, search, CLI, managed skill installer and tests use the updated paths. Added --storage and Termux --setup-storage. New project memory and skills use workspace-specific folders. Existing records win on collision. Runtime private catalogs are present on this laptop outside Git.

Format, workspace check, Clippy with warnings, 142 tests and Linux release (17,592,136 bytes) passed. The PTY migration, checkpoint, reset and relaunch test passed. A second disposable test resumed a copied conversation and preserved all 40 existing session IDs and the full 52-entry prompt list. Original record modification times remained unchanged. Both aarch64-linux-android and armv7-linux-androideabi passed cargo check. No Windows toolchain, Android device or Termux permissions test was available.

### Phase 16 · Startup and plugin health

Terminal plugin_health, events, picker, status and chat plus SDK disconnect handling. Users select required or optional startup checks. The composer stays editable while required checks gate submission. Cancellable discovery has a timeout and one delayed retry. The in-memory cache holds discovered names and results. Health refreshes on startup, manual retry and actual connections. Continuous polling is not enabled.

144 tests passed, formatting and workspace check passed, Clippy completed with warnings. Linux release 17,709,888 bytes. tests/plugin_pty.py passed with a real stdio fixture process and an independent failed launch. See [plugin commands](PLUGINS.md).

### Phase 17 · ExoMotion editor integration

Added the optional loopback plugin, service checks, bounded tool selection, private preview artifacts and an opt-in integration test. Changed SDK mcp, terminal plugin health, chat, session reset and tests. A missing editor remains nonfatal. See [editor test and preview](PLUGINS.md).

Offline compilation of the local ExoMotion worktree succeeded. Launched the real executable in mcp-stdio mode with an isolated project library. The ExoFlow SDK discovered 89 tools, created a 640 × 360 project, rotated and renamed a layer, added box blur, sought to frame 30, verified a 3,286-pixel difference, handled a missing layer and confirmed persisted state after reconnect. Inspected the resulting PNG. Linux release 17,751,720 bytes. Format, check, Clippy with warnings, 146 ordinary tests, two terminal PTY suites and the opt-in SDK test passed. The hosted DeepSeek request failed at DNS resolution (curl 6). The live HTTP endpoint and model-driven editing remain unverified.

### Phase 18 · Background terminals

Added /cshell start COMMAND, /cshell, /cshell stop ID. Commands require a confirmation and Agent mode. Job IDs refer only to processes launched by this instance. The SDK publishes the actual PID. Enter opens output, arrows navigate or pan, Home and End jump, Esc closes. Exit and reset cancel managed jobs. Limits are four active jobs, twelve records, 24 hours per background job and a bounded 512 KiB final capture. Logs remain in memory. Disk logging and Windows descendant process containment remain open.

Changed SDK shell and context, terminal jobs, commands, events, renderer, health and PTY test. Workspace checks, Clippy with warnings, 148 tests, and a Linux terminal launch, confirmation, exit and output inspection passed. Tests include a nonzero exit, unrelated ID rejection, cancellation and a Unicode tail. Linux release 17,815,672 bytes.

### Phase 19 · Inspectable workers and scheduled requests

Replaced numeric toggle commands with /subagent and /subagents. Enter opens recent worker messages, tool results, state, elapsed time and token use. Use /subagent stop ID for targeted cancellation. A task heuristic recommends a smaller team when appropriate. Worker requests are spaced by provider with configurable small, medium and large workerCooldown seconds (5, 10, 20 defaults). Numeric Retry-After, jitter, bounded retries and low-memory concurrency reduction are active. Workers serialize permissions and mutations. Shared files still require human review for semantic conflicts. The main model is prompted to verify the final result.

Changed agent inspector, subagents, scheduler, terminal rendering, chat events, provider and gateway adapters. Fixed the old exact-delay test to enforce the 3–3.5 second range. Format, check, Clippy with warnings, 151 tests and Linux release passed (17,840,400 bytes). One test process was interrupted and rerun. Live provider quotas, HTTP-date retry values and independent worktree isolation remain open.

### Phase 20 · Independent side conversations

Use /btw QUESTION, /btw to inspect, /btw stop and /btw clear. The bounded in-memory side transcript shares the worker viewer, has its own cancellation token, receives no project context or tools and leaves the primary history untouched. Esc closes the viewer. Session usage includes the side request separately from primary conversation totals. The viewer updates when a side response completes.

Changed terminal side module, events, registry and rendering. Format, check, Clippy with warnings, 152 tests and Linux release passed (17,908,640 bytes). Test covered an isolated reply, tool rejection and return to the main view. The first test process was interrupted and successfully rerun. Live simultaneous model access has not been tested.

### Phase 21 · Productivity

Added /goal objective | criteria, /goal resume and /goal cancel with validated progress, blockers, next action and a request budget (goalSteps, default 8). Sessions retain the objective. A restored run needs explicit resumption. A model's completion report remains labeled as such. Shift+Tab, /mode and /diff were integrated earlier. /raw shows the latest assistant text with conservative line filtering. /ide file:line looks for a local editor. No GUI was available to inspect.

src/terminal/{mod,chat,session,events,goal,productivity}.rs and the ignore dependency now implement lazy #file and #"folder with spaces" completion in the current workspace. Four bounded excerpts per turn are untrusted user content. Hidden, ignored, protected and linked paths are excluded. Removed the fallback that asked for a shell retry outside the workspace. External absolute paths stay disabled. Workspace checks passed with 154 tests, one separately run integration test and 18,382,024 Linux release bytes.

### Phase 22 · Effort

src/terminal/{effort,mod,performance,chat,side,subagents}.rs and SDK gateway/providers now enforce explicit per-model capabilities. /effort persists a selection, /status labels the mode, and unsupported models receive no parameter. Private profile instructions are applied to request-local prompts only. The workspace suite passed 156 tests. Linux release 18,399,992 bytes. No authenticated provider probe was available.

### Phase 23 · Context budgets and recovery

src/terminal/{context,chat,events,mod,performance}.rs and settings now support /context auto, previous low/medium/high caps and /compact. Set a verified provider context or modelWindows entry in settings. Automatic requests cap configured windows at 128k for private free models and 256k otherwise. Unknown models have a conservative 16,384 fallback. Token counts use a byte estimate. The dashboard shows a history ceiling, individual requests also deduct actual instructions and tool definitions. Oversized requests can still be rejected by providers with unknown windows or a different tokenizer.

A tool-free summarization call preserves whole recent turns up to ~15k tokens. Reject incomplete exchanges, unstructured or nonshrinking results, cancellation and failed checkpoint writes. A successful run prints a /restore ID. One very large turn or a summary input larger than its window stops safely. Tested 156 workspace tests and a Linux build of 18,586,816 bytes. Live summaries were unavailable.

### Phase 24 · Tasks

Added src/terminal/tasks.rs with /tasks add TITLE | after 1,2 and /tasks start, block, pending, cancel, done or assign ID WORKER. Completion is user-confirmed. Assignments reference a known worker and are tracking metadata. Progress appears above the transcript. Alt+Right opens workers and Alt+Left opens tasks. Left/Right cycles from the management lists. Updated mod, agents, render, dashboard, context and session persistence. Dependency, status and serialization checks passed in a 157-test suite. Linux release 18,583,072 bytes.

### Phase 25 · Plugin recommendations

src/terminal/{recommend,mod,plugin_health}.rs now offer explicit per-turn mentions for matching healthy MCP tools and enabled private skills. No downloads or new plugins are authorized by accepting. Continue without a plugin dismisses it for this run. Permanent dismissal persists. Esc restores the draft. The ExoMotion heuristic checks for an editing action and an editor-specific object. 158 tests passed. Linux release 18,604,824 bytes.

### Phase 26 · Health and flow control

Added process CPU sampling via rustix on Linux and Android, render cache rows, slow frame and batched event counts, activity and queue alerts in /health and /doctor. Terminal input is bounded. Streaming text and shell output use 96 backpressure slots with control events independently deliverable. A low available-memory reading reduces worker concurrency, pauses animations and evicts derived caches. No new idle polling. Modified terminal performance, mod, chat, jobs, render and events plus dependencies. 159 tests passed. Linux release 18,591,472 bytes. Control events remain on an unbounded channel and the health check cannot diagnose a totally frozen process from inside that process.

### Phase 27 · Release optimization

Phase 26 Linux baseline 18,591,472 bytes. Stripping alone gave 14,104,904 bytes. The CLI-only s optimization trial gave 13,190,920 bytes. The selected package profile in Cargo.toml retains normal dependency optimization and unwind behavior. No need for another feature split to meet 30 MB. The optional local ExoMotion probe now checks TCP readiness before allocating an HTTP client. Linux returning-user idle RSS dropped from 11,016 to 8,688 KiB across the two exploratory runs. Concurrent builds affected latency so final numbers are measured separately.

An index-only public build with no private bundles passed format, check, Clippy (warnings), 159 tests and release at 13,199,504 Linux bytes. Preliminary Android API 24 cross-builds also linked successfully. No Windows Rust standard library is installed. The dependency tree shows proc-macro syn 2 and 3 plus duplicate libc compilation contexts. cargo-bloat and cargo-llvm-lines were unavailable.

### Phase 28 · Security and reliability

Added terminal/access.rs. Main turns, workers and background jobs use Ask, Workspace and Read only. Plan remains read only. Workspace allows targeted local edits and creates, with explicit approval for shell, network, full rewrites, MCP and persistent memory. Legacy always-allow settings migrate to Workspace. Approved shells still have the user's OS privileges. Permission dialogs now show scrollable arguments, fixed choices and conservative credential masking. The SDK strips provider environment variables from shell children, disables discovery redirects and limits discovery response size. HTTP errors omit URLs. /raw masks private key blocks.

The session loader retains the launch workspace and treats imported role metadata as untrusted. Added prompt backups, filtered internal control messages during recovery, restricted storage ancestors and avoided retaining entire transcripts when listing sessions. Android fallback migration now survives prior resets. See [storage notes](STORAGE.md) for inaccessible shared data. Tests for shell permission denial, history recovery, prompt errors, access migration and task restoration passed. 174 tests plus a separately run editor integration. Clean Clippy. Linux release 13,195,088 bytes after retrying an interrupted build. A disposable copy restored 42 session IDs and 55 previous prompts. Original file modification times remained unchanged.

### Phase 29 · Linux QA

The new PTY test reproduced missed redraws on an idle 38 to 96 column resize. The input-thread fallback integrated during Phase 28 now repaints without focus or key input. Added tests/productivity_pty.py for task restoration, checkpoint branching, Ctrl+C, NO_COLOR and preferences. Added tests/measure_pty.py for reproducible local medians. Corrected a legacy ten-second gate shared by all normal free provider requests in the SDK gateway. The new provider retry module records only rate-limited origins. A 429 delays subsequent requests to that origin using numeric Retry-After or ten seconds by default. Waiting is cancellable. No automatic retry after partial output.

Linux fmt, workspace check, Clippy with warnings denied, 134 app and 41 SDK tests, separate ExoMotion integration, all three PTY suites and locked release passed. Release 13,219,480 bytes. Checked a disposable copy with 42 session IDs and 55 prompt entries. Original file mtimes remained identical. Scanned the binary for the private hostname and local routing instructions. Windows runtime and live HTTP services remain unverified. Android work is deferred in [.reminder/android](../../.reminder/android).

### Phase 30 · Linux terminal and release review

Refined src/ui/dashboard.rs and mascot.rs plus terminal render, snapshots, mod and performance. Added compact setup and composer hints, access and task states, symmetric ears and full-row picker selection. Reviewed the actual rendered [desktop](desktop.png), [narrow](mobile.png) and [access picker](access.png) frames. Chat and subagent eligibility now use registered tools or an installed structured adapter for private models. Verified all 38 commands and ten aliases in the [command guide](COMMANDS.md) against the registry.

Final Linux checks passed with 134 app and 41 SDK tests, the opt-in ExoMotion stdio test, three PTY suites, formatting, workspace check, Clippy with warnings denied, locked release and private provider binary scan. Final executable 13,230,072 bytes. Paired idle measurements were 8,528 KiB RSS, 8.047 ms startup and 0.364 ms first slash output. See the [report](EXOFLOW_DEVELOPMENT_REPORT.md) for the baseline, outstanding live integrations and platform limitations. Android is deferred per request.

### Phases 26 and 29 · Linux terminal stress regression

Added tests/stress_pty.py. The first long run was interrupted externally. A 200-cycle run passed. With a three-millisecond output quiet interval, 600 cycles passed on the unchanged release in 31.09 seconds. Across 3,600 active resizes the terminal returned to the paste marker each cycle, opened the access picker and handled Ctrl+C. The health command responded and the process exited cleanly. RSS increased by 192 KiB from cycle ten to cycle 600. See the [report](EXOFLOW_DEVELOPMENT_REPORT.md). Live provider and sustained memory pressure testing remain open.

### Follow-up · Phases 8, 10, 12, 19 and 28 · Agent and worker continuation

**Implemented and tested locally.** A text-only promise ended the main turn without a tool request. Worker replies could also stop after a progress announcement. Waiting for a whole worker batch held free slots until its slowest member returned.

- Added shared progress decisions in crates/exoflow-sdk/src/turn.rs, protocol handling in api.rs, tool descriptions in tools/mod.rs and updated src/prompts/build_system_prompt.rs. The main and worker loops request a bounded correction, preserve actual tool results, honor denial and report a repeated stall as unverified. See [loop limits](PROVIDERS.md).
- Updated src/terminal/chat.rs, folder.rs, mod.rs and subagents.rs. An absolute directory explicitly named in the prompt can be approved for one turn of main-agent inspection. It does not expand worker access. Each worker frees its slot on exit. The scheduler records a failed assignment separately and keeps its siblings running.
- Replayed the reported directory request and exact introductory reply with a deterministic provider, an actual temporary directory and both permission decisions. The approved test lists the directory and reads its file. Other tests cover repeated announcements, ordinary final replies, blocker reports, worker failure isolation, edits, denial, cancellation and budgets. Linux workspace tests passed with 151 app and 43 SDK tests. The separate local ExoMotion test passed with 89 tools and 3,286 changed preview pixels.
- Follow-up needed on the real private provider when DNS works. Detection of natural-language promises is heuristic. A tool call alone cannot establish that a long review covered every file. The existing safeguards and turn budgets still apply.

### Follow-up · Phases 1–7, 13, 15, 21–22 and 29–30 · Desktop and narrow terminals

**Implemented and tested on Linux.** The old dashboard took most of a narrow viewport, the transcript retained a redundant title, and theme previews disappeared at mobile widths. The home tabs looked interactive without supporting ordinary arrow navigation. Two command paths exposed MCP separately.

- Updated src/ui/{box,dashboard,mascot,rgb,theme}.rs and the terminal render, snapshots, tasks and input handling. The compact solid home panel includes the reference-inspired white and lime fox. Empty-input arrows move between tabs. Chat uses the first row for content and puts operation feedback above the composer. The narrow theme picker stacks its syntax preview. Folder suggestions and quoted completion are in productivity.rs.
- Added status.rs and plugin_view.rs. Updated mod.rs, effort.rs, side.rs, performance.rs, scheduler.rs, plugin_health.rs and plugins.rs. Session tabs use recorded usage. The RGB slider previews actual choices. Plugin search, details, tab navigation and management share one browser. Server controls moved to `/plugins mcp`. The [guide](COMMANDS.md) matches all 37 commands and ten aliases.
- Updated tests/plugin_pty.py and tests/productivity_pty.py. Passed formatting, locked check, Clippy with warnings denied, 194 workspace tests, the separate ExoMotion test, four Linux PTY suites and locked release. The longer run passed 600 cycles and 3,600 resizes in 26.09 seconds with a sampled peak of 8,928 KiB. The Linux executable is 13,288,504 bytes. Measured median idle RSS was 8,668 KiB, dashboard startup 7.908 ms and slash to first output 0.346 ms. The private hostname was absent from the executable.
- Reviewed the [captured frames and measurements](EXOFLOW_DEVELOPMENT_REPORT.md). The marketplace uses the local catalog. Live provider behavior, Windows and physical mobile interaction remain unverified. Android stays deferred in [.reminder/android](../../.reminder/android).

### Follow-up · Phases 8, 12 and 28 · Direct folder reads

**Implemented and verified locally.** A repeated promise from the provider still left an explicit directory request with no tool execution. The earlier regression relied on the next reply containing a valid tree call. The new path works when the provider never emits one.

- In crates/exoflow-sdk/src/turn.rs a narrow parser recognizes a direct request with a single explicit directory. The client resolves that directory from the current prompt in src/terminal/folder.rs. src/terminal/chat.rs asks for a one-turn external read grant before inspection or inference and limits the direct turn to inspection tools. The local reader in crates/exoflow-sdk/src/tools/inspection.rs uses the existing ignore dependency, with limits for time, depth, entries and bytes. src/ui/animation.rs identifies this operation as reading.
- The user sees the local count and an expandable inventory. The model receives bounded excerpts. An unanswered request for analysis is distinguished from a successful local scan. The ordinary model-driven path still handles general instructions and workers.
- The workspace tests passed with 163 app and 45 SDK tests. Additional opt-in checks passed. With the provider replaced by repeated announcements, the actual skills-main directory yielded 17 text files, 126,631 bytes and two skipped entries. The automated permission decision is restricted to the opt-in fixture. No folder content went over the network in this test. The local ExoMotion test discovered 89 tools and verified 3,286 changed preview pixels.
- Follow-up remains for live inference. DNS resolution for the private endpoint failed in this environment. The [provider notes](PROVIDERS.md) explain the inspection limits and how to run the offline regression.

### Follow-up · Phases 1–7, 15, 21 and 29–30 · Chat, mouse and composer

**Implemented and tested on Linux.** The old home-only drawing branch lost the entire panel on submission. The footer did not reserve a gap. The composer submitted slash prefixes immediately, inserted raw drops without separators and lacked plugin suggestions. The theme sample followed the choices.

- Updated src/terminal/render.rs and src/ui/{dashboard,mascot,theme}.rs for a pinned, clickable panel, emerald fox, measured footer spacing, top syntax preview and compact exit summary. The summary omits zero tool counts and provides a copyable resume command only after a successful save. Short viewports reserve space for the transcript first.
- Updated src/terminal/{mod,commands,mentions,productivity}.rs for a queued next-turn mode, prefix completion, enabled plugin and skill suggestions, and path separation. Press Enter on `/b` to complete `/btw `. The next Enter submits the finished question. See the [command guide](COMMANDS.md).
- Added tests in src/terminal/snapshots.rs, the affected modules and tests/terminal_pty.py. Fixed a draft lost on clicking Help and a clipped Tasks hint detected at 38 columns. Mouse test events exercise 38, 53 and 100 columns. Footer tests cover widths 1 through 145. Reviewed [rendered frames](EXOFLOW_DEVELOPMENT_REPORT.md#rendered-terminal-captures) including chat, theme and mentions.
- Final Linux verification passed formatting, workspace check, Clippy with warnings denied, 163 app and 45 SDK tests, two additional opt-in checks, locked release and four PTY suites. The extended stress run handled 600 cycles and 3,600 size changes in 34.76 seconds. The 13,405,560-byte executable measured 8,540 KiB idle RSS, 9.756 ms median startup and 0.237 ms median slash response to first output byte. Streaming latency remains unmeasured.
- Native terminal emulators vary in how they report a drag. Bracketed paste supports immediate spacing. Raw keystrokes allow a conservative correction on submit for recognized verbs and existing absolute paths. Live DeepSeek, physical device behavior and Windows remain unverified. Android remains deferred.

### Phases 6 and 7 · New chat

Added `/new` to the command registry, autocomplete and help in src/terminal/mod.rs. It saves the old session before switching IDs and shares its reset path with `/clear` and `/cls`. The active workspace, user preferences and previous prompts stay available. Empty chats do not create extra saved sessions. A busy turn or failed save leaves the original chat intact. Both focused Rust tests passed. The Linux test in tests/terminal_pty.py verified switching to a fresh chat and reopening the renamed original via `/convo`.

### Follow-up · Phases 10–12 · Provider cleanup

Removed the separate FreeLLMAPI source, catalog fetch, SDK gateway options and terminal configuration. The settings migration drops its obsolete fields on the next save. Restoring a session with that source leaves model selection open for the user. The separate private Exocore catalog and registered providers remain available. Updated the recommendation fixture to use a supported model identifier. The isolated public tree passed 165 app and 45 SDK tests.

### Follow-up · Phases 8, 15, 18, 19 and 28 · Full access

The access picker now offers an explicit, temporary Full access mode. Updated terminal access, chat, jobs, recommendations, workers and the footer. Enabled MCP servers still require a current mention. Full access skips the connection and individual call prompts. Agent tools run with the user's OS permissions. Plan, path checks and install confirmations remain in effect.

Five targeted tests passed, including a real stdio MCP fixture, a shell worker and a background job. The responsive [picker capture](access.png) and Linux PTY test verified the menu, prompt-free job launch and return to normal approvals on restart. The service-specific HTTP path remains unverified.

### Follow-up · Phases 10, 11, 28 and 29 · ExoLlmAI login

- The old discovery event converted every error to text, leaving the interface unable to distinguish authentication failures from transport problems. The SDK now returns typed errors. The dedicated terminal login field handles missing and rejected credentials, paste, retry and cancellation without entering the composer. A rejected bearer is evicted. A saved profile can request a new key after restart.
- Updated crates/exoflow-sdk/src/providers/{mod,exollmai}.rs, src/terminal/{mod,events,providers,exo_login,render,snapshots}.rs and tests/terminal_pty.py. Reviewed the [53-column login capture](exollmai-login.png) and verified masking at five terminal sizes. See [provider setup](PROVIDERS.md#exollmai-v1).
- Linux fmt, workspace check, Clippy with warnings denied, 173 app tests, 47 SDK tests, two opt-in tests, the locked release build and all four PTY suites passed. The local directory test read 17 files. ExoMotion stdio returned 89 tools and 3,286 changed preview pixels. No private endpoint or retired provider menu was present in the release scan.
- The release measured 13,426,008 bytes. Median startup was 7.548 ms, idle RSS was 8,668 KiB and slash input to first output was 0.407 ms. The 600-cycle stress run handled 3,600 resizes and peaked at 9,132 KiB sampled RSS. See the [performance table](EXOFLOW_DEVELOPMENT_REPORT.md#performance).
- Live service authentication remains to be checked with an available server. Socket binding was blocked, so tests used constructed HTTP responses, the real auth request builder and Linux pseudo-terminals. Windows remains unverified. Android is deferred.

### Follow-up · Phases 10, 11 and 28 · Stable provider destinations

Two services offering the same model could previously overwrite one provider ID. The SDK now keeps ExoLlmAI names separate across endpoints and model IDs that produce the same display name. Registration checks existing targets before sending a validation request and checks again before saving. A malformed, invalid or oversized provider catalog blocks registration and remains untouched. Updated the SDK provider modules and terminal Fusion label. Workspace check, 14 focused provider tests and SDK Clippy passed. The write lock coordinates registration within one process.

### Follow-up · Phases 10, 11, 28 and 29 · Authentication during validation and chat

A successful model list can precede an HTTP 401 at the chat endpoint. The SDK now holds that one POST until the terminal replies through a dedicated channel. Model validation and ordinary interactive chat can retry the challenged request up to three times with user-provided credentials. No tool or entire agent turn is replayed. Background callers use available credentials and never open competing prompts. Saved ExoLlmAI profiles with missing environment variables now request a temporary key.

Discovery stages the credential until the UI accepts a valid catalog. Cancellation preserves an existing composer draft and restores a pending request to the front of the queue if necessary. The queue pauses for review. The key cache separates exact endpoints and named environment credentials.

- Updated SDK gateway and provider modules, terminal chat, events, login, provider registration, rendering and queue handling. Extended tests/terminal_pty.py to cover both restored profile types.
- Linux fmt, workspace check, Clippy with warnings denied, 175 app tests, 53 SDK tests, two opt-in checks and four terminal suites passed. The provider tests use simulated HTTP responses and check identical POST bodies, revocation, cancellation, account separation and the retry ceiling. Live ExoLlmAI authentication remains unverified.
- The updated release is 13,486,328 bytes. The median startup measured 9.769 ms, slash input to first byte 0.315 ms and idle RSS 8,440 KiB. The 600-cycle test handled 3,600 resizes in 25.21 seconds with a sampled peak of 8,788 KiB. See the [Linux report](EXOFLOW_DEVELOPMENT_REPORT.md) and [login guide](PROVIDERS.md#exollmai-v1).

### Follow-up · Phases 6, 10, 11 and 28 · Remember provider connections

Earlier builds held pasted keys in process memory. They also discarded an ExoLlmAI server address unless a model was registered. The current build saves validated URLs and encrypted credentials under `~/exocore/exFlow/` on Linux. Existing chats and memory stay in `~/exocore/exoflow/`. The previous provider catalog remains readable until a successful registration writes the new one. Keys lost when an earlier build closed require one new entry.

- SDK config, providers/{connections,vault,exollmai,mod} and the terminal registration, event and rendering paths now support [masked custom key entry](custom-login.png) and [ExoLlmAI login](exollmai-login.png). Only a successful discovery or validation commits a new registration credential. A later HTTP 401 removes the matching rejected credential. `--storage` shows the separate roots. See [storage and reset](STORAGE.md#provider-connections).
- SDK tools/{protocol,search,inspection} exclude both private roots. Mention, folder, shell and ripgrep checks cover the boundaries. The app uses AWS-LC AES-256-GCM with a private local key. The protection does not extend to processes running with the same OS privileges. Confirmed reset removes the app-owned credential files, registrations and server list.
- Verified using two Linux processes with disposable profiles. One saved a hosted server and keys. The other loaded the stored endpoint and authenticated requests for ExoLlmAI, Chat Completions, Responses, Anthropic and Exocore. Checked the encrypted file for raw test values, wrong endpoint, tampering, key rotation, concurrent writes and reset. The HTTP tests use simulated responses because local socket binding was blocked. No personal keys were used.
- Formatting, workspace check, Clippy with warnings denied, 179 app tests, 60 SDK tests, two opt-in integrations, locked release and four PTY suites passed. The PTY covered custom key paste and cancellation, saved server selection, and reset that preserved an unrelated file. The 13,592,352-byte release measured 8,684 KiB idle RSS, 7.266 ms median startup and 0.238 ms from slash input to first output. The 600-cycle test handled 3,600 resizes in 24.89 seconds and peaked at 9,172 KiB sampled RSS.
- Remaining checks include live hosted and local authentication and Windows runtime storage. Android remains deferred. [Updated report](EXOFLOW_DEVELOPMENT_REPORT.md)

### Follow-up · Phases 7, 10 and 11 · Switch and search models

Selecting a discovered ExoLlmAI model used to start a second generation request and leave the old model active. ExoFlow now saves the catalog entry and switches in one action. Only manual custom registration tests generation. A successful catalog lookup confirms discovery and credentials for that endpoint. Chat availability is checked on the first real request.

- Updated SDK providers/{mod,exollmai}, terminal model_picker, providers, exo_login, mod, render, status and performance. The [model search](model-search.png) uses stable profile IDs, typed or pasted filters and advertised display names. New chats and restored sessions use their saved model. An explicit startup override wins.
- Passed the isolated Linux selection test with no network runtime, duplicate-label and empty-result tests, render checks at 38, 20 and 1 columns and the 38-column PTY switch and restart test. Unknown or missing profiles cannot receive an unsent prompt. Live hosted inference and native Termux remain unverified.

### Follow-up · Phases 10, 11, 22 and 29 · Exocore Thinking and first chat

The previous client ignored a provider event format and could treat reasoning text as part of the assistant reply. The SDK now detects `reasoning_content` and `reasoning` in supported JSON and streaming responses. It reports activity without forwarding the contents to the terminal, conversation or text-based tool adapters. Activity without a final answer or tool call cannot finish a turn successfully.

- Added [Thinking](thinking.png) under `/thinking` and `/think`, with saved on and off choices for each model. The main agent receives planning and verification guidance when enabled. The two Exocore free models start on. Registered Chat Completions and Exocore profiles, including ExoLlmAI, can opt in. The footer shows the setting when space allows. The live indicator requires a provider event. Native reasoning levels stay under `/effort`.
- Updated SDK api, gateway and providers/{mod,streaming,exollmai}. The terminal changes cover thinking, mod, model_picker, chat, status, render, snapshots and tests/terminal_pty.py. The provider's optional `display_name` is for the UI only. Existing JSON profiles load without it. SDK callers constructing a Provider literal can pass `display_name: None`.
- A disposable profile test builds the first authenticated chat request for the selected ExoLlmAI model both before and after a process restart. Each request uses the catalog ID, stream flag, supplied tools and actual user turn. The request builder is real and the HTTP response is simulated.
- Linux check, formatting, Clippy with warnings denied, 185 app tests and 64 SDK tests passed. The offline folder check read 17 files. The ExoMotion stdio test discovered 89 tools and verified 3,286 changed preview pixels. The 38-column PTY checks cover search, paste, selection, restart, session restoration and the Thinking toggle.
- Remaining checks include a live ExoLlmAI session, remote free models, native Termux and Windows. Local network sockets were blocked. The reported check message was supplied as text after the screenshot URL failed to resolve.
- Four release PTY suites passed. The stress run covered 600 cycles and 3,600 resizes in 24.86 seconds, with a sampled peak of 9,352 KiB. The debug binary also passed the terminal PTY suite. Linux release size was 13,592,696 bytes. Three fresh process runs gave a median 7.246 ms startup, 8,716 KiB idle RSS, 0.0% idle CPU and 0.497 ms to the first output byte after slash input. See the [updated report](EXOFLOW_DEVELOPMENT_REPORT.md) and [39 commands](COMMANDS.md).

### Linux launcher · 31 December 2026

Installed `~/.local/bin/exoflow` as a user-local symlink to `~/Documents/exoFlow-rs/target/release/exoflow`. Run `exoflow` from the project you want to work in. The link picks up new release builds automatically. After `cargo clean`, rebuild with `cargo build --release --locked` in the ExoFlow checkout. Verified `exoflow --version` from `/tmp` and a fresh Bash login shell in the home directory. Both returned ExoFlow v0.1.0.

### 31 December 2026 · Phases 8–10, 12 and 19 · Tool execution and conversation repair

**Implemented.** The old text adapter expected JSON to occupy an entire reply. A prose preamble committed the remaining stream to chat. On a live project trial, the model also copied the old tool history format and wrote its own apparent results. The terminal now keeps possible action payloads out of chat while the SDK checks them against the active schemas. Old inspection transcripts can request fresh reads. The host discards simulated results, and ambiguous or malformed calls go through bounded correction.

- Added public names for all 13 built-ins plus the conditional worker and goal tools. The SDK maps the public and legacy names to the same executor and applies the existing permission policy. The provider schemas, main and worker history, prompt, permission dialog and [rendered cards](tool-tree.png) use the new names. MCP aliases retain their server identity. See [the catalog](PROVIDERS.md#exocore-tool-names).
- An unqualified `can you read all` or `paki read lahat` now triggers a bounded local scan in a project. No automatic home or filesystem-root scan is inferred. Complete evidence goes straight to a summary. Partial evidence retains read-only follow-up tools. A local scan reports its limits and keeps raw excerpts out of saved conversation history.
- SDK files cover api.rs, api/tool_text.rs, gateway.rs, providers/mod.rs, tools/{base,inspection,mod,names}.rs and turn.rs. UI and orchestration files cover prompts/build_system_prompt.rs, terminal/{access,chat,folder,goal,render,snapshots,subagents}.rs and ui/animation.rs.
- The [project regression](../../src/terminal/project_test.rs) exercises approved and denied writes, compilation, correction of a wrong answer and independent execution. The [loopback PTY fixture](../../tests/tool_pty.py) checks six real file actions with fragmented streamed arguments, transcript persistence, correct termination and an old tool spelling. These fixtures script model decisions.
- A live DeepSeek run created [Rain Garden](rain-garden.png) in an isolated empty workspace, performed two SDK reads and finished. Both reads matched the files on disk. Chromium rendered the heading and CSS. A later synthetic directory test attempted an invalid path and a separate edit test reached the provider's daily limit. The small-folder summary fix was verified offline. A future live run should retest edits and small-folder summarization when quota is available.

### 31 December 2026 · Phases 5 and 29 · Linux terminal input

A stress failure left three unread key bytes in the PTY when resize and cursor movement arrived together. The previous Linux input backend could miss a readiness event. Cargo.toml and Cargo.lock select Crossterm's level-triggered polling backend on Linux only. The PTY harnesses give each subprocess its own session so that terminal size comes from the test PTY. The updated terminal suite also checks a pathless folder read at 53 columns. Windows and Android remain unverified.

The first polling change fixed the dropped input but used about 2% idle CPU over a one-second sample. The terminal now waits up to 500 ms after an idle poll and returns to 50 ms after an event. A key or resize wakes either wait immediately.

**Final verification.** Two Linux runs passed formatting, workspace checks, Clippy with warnings denied, 191 app tests, 72 SDK tests, both opt-in integrations and five release PTY suites. Each stress run exercised 600 cycles and 3,600 resizes. The release weighs 13,616,632 bytes. The final standalone three-sample median was 8,708 KiB idle RSS, 7.375 ms to the dashboard, 0.362 ms to the first slash response byte and 0.0% CPU over one second. CPU precision is limited by clock ticks. A separate five-second idle check had a median of 0.2% across three samples. See [verification and open integrations](EXOFLOW_DEVELOPMENT_REPORT.md#verification).

### 31 December 2026 · Phases 12, 13, 23 and 29 · DeepSeek - Free message limit

**Implemented on Linux.** The text adapter combined system instructions, repeated tool descriptions, chat, excerpts and tool results into one field. A valid token budget could still produce the provider error `The messages.0.content field must not be greater than 20000 characters.`

- `crates/exoflow-sdk/src/api.rs` and `api/free_budget.rs` measure the decoded field in UTF-16 units, compact tool metadata, preserve the current prompt and system instructions, and fit recent exchanges into 20,000 units. The most recent oversized result gets a labelled preview. A follow-up can retain the previous question and answer without the intervening tools. A confirmed service length rejection above 18,000 units allows a single smaller attempt.
- `src/prompts/build_system_prompt.rs`, `src/prompts/context.rs` and `src/terminal/chat.rs` bound automatic context and avoid sending a second oversized request to summarize the conversation first. Smaller configured windows still use the token check. The temporary view never replaces local history. The SDK refuses an oversized current instruction or checkpoint instead of sending part of it.
- `crates/exoflow-sdk/src/gateway.rs` forwards the reduction event, `usage.rs` uses the transmitted length for estimates, and the terminal reports the change once per turn. See [provider behavior](PROVIDERS.md#deepseek---free-message-size).
- Two [loopback HTTPS terminal trials](../../tests/deepseek_pty.py) each read four logs, created and verified a report and sent a follow-up containing the prior answer. Each saved 72,445 tool-result characters. Eight requests measured 13,501, 20,000, 20,000, 20,000, 20,000, 6,548, 6,714 and 6,462 units. The test server scripted the decisions. The release CLI performed the file actions.
- The five added Rust tests cover the exact boundary, escaped and Unicode input, refusing an oversized checkpoint before transport, JSON and XML routing, server rejection and stream fallback, usage estimates, and a 100,000-character session. The live provider had already reported a daily cap. A live retry with a long session remains unverified.
- Two isolated Linux runs passed formatting, workspace checks, Clippy with warnings denied, 192 app tests, 76 SDK tests, both opt-in integrations and all six release PTY suites. Each stress run covered 600 cycles and 3,600 resizes. The release grew from 13,616,632 to 13,642,472 bytes. A standalone three-sample median measured 8,748 KiB idle RSS, 7.456 ms to the dashboard and 0.202 ms from slash to first output. Android and Windows remain unverified.

### 31 December 2026 · Phases 12, 23 and 29 · Automatic compaction

**Enabled by default for DeepSeek - Free.** The earlier adapter change limited individual requests, but bypassed the history compactor. Manual summaries also sent the entire transcript in a single request.

- `src/terminal/chat.rs` checks history before inference and after the final answer. The second check needs no slash command or follow-up message. The full answer is persisted before compacting. Active tool exchanges stay together. A failed preflight compaction does not trigger another attempt on the same turn.
- `src/terminal/context.rs` and `src/terminal/context/deepseek.rs` use the higher of the token and estimated character percentages. The trigger is 85% of the history allowance, with a 12,000-unit target inside the 20,000-unit field. Long logs can shrink locally. A text summary can use up to eight tool-free requests, each carrying the previous summary forward. ExoFlow validates each response and saves the original to a restorable checkpoint before accepting a smaller history. An interrupted or invalid summary leaves history intact.
- `src/terminal/mod.rs`, `status.rs` and `performance.rs` report the shared history estimate and automatic behavior. [Provider notes](PROVIDERS.md#automatic-compaction-on-deepseek---free) and [command guide](COMMANDS.md) describe the thresholds and restoration.
- The [release terminal test](../../tests/deepseek_pty.py) verified an automatic checkpoint after 72,445 characters of real tool results, before any follow-up. It exercised malformed summary recovery, manual compaction, title preservation and `/restore` into another session. A long Unicode answer triggered three automatic summary requests measuring 12,656, 12,875 and 3,093 UTF-16 units. The local HTTPS provider scripted the decisions. Live DeepSeek remains unverified after the daily cap. Android and Windows were not tested.
- Two Linux runs passed formatting, workspace checks, Clippy with warnings denied, 196 app tests, 76 SDK tests, both opt-in integrations and all six terminal suites. The release changed from 13,642,472 to 13,655,304 bytes. Standalone medians measured 8,760 KiB idle RSS, 7.334 ms to the dashboard and 0.311 ms to first slash output.

## 2026-12-31 · Phase 9 conversation rendering and terminal input

**Status**  Implemented and exercised on Linux. Physical Android and Windows validation remain open.

- Replaced repeated tool cards with an inline group, chronological child rows and independently expandable command results. Added narrative bullets, relative paths, worker boundaries, compact diagnostics, a running indicator and syntax highlighting with secret redaction. The [interaction guide](CONVERSATION.md) includes preferences, six widths and [before](conversation-before.png) and [after](conversation-after.png) terminal captures.
- `src/terminal/events.rs`, `chat.rs`, `folder.rs` and `subagents.rs` identify each invocation from start through completion, including cancellation and late chunks. `activity.rs` owns view state and pairs saved results by call ID. Opening rows leaves prompts, token counts, compaction and provider messages unchanged.
- `src/terminal/render.rs`, `render/history.rs`, `render/details.rs`, `access.rs` and `src/ui/theme.rs` handle row reuse, viewport anchors, terminal safety, command highlighting, theme colors and narrow layouts. `src/terminal/mod.rs`, `suspend.rs`, `Cargo.toml` and `Cargo.lock` integrate selection, focus, saved preferences and terminal recovery.
- Regression coverage lives in `src/terminal/snapshots.rs`, `project_test.rs`, the event, detail and terminal modules, and `tests/{conversation,suspend,terminal,tool}_pty.py`. A wheel event at the scroll limit now preserves the click map. The PTY checks use bracketed paste for a draft and strip ANSI styles before matching highlighted HTML.
- Formatting, workspace check, Clippy with warnings denied, 212 app tests, 76 SDK tests, the directory and ExoMotion integrations and release builds passed on Linux. The local directory check read 17 text files. ExoMotion exposed 89 tools and editing changed 3,286 pixels in the disposable preview. Local streaming tests verified tool results and automatic and manual compaction with checkpoint restoration.
- At 10,000 consecutive calls the median redraw fell from 2.151 to 0.420 ms. Processing the batch increased from 38.031 to 39.675 ms. The Linux release grew from 13,655,304 to 13,758,816 bytes. The final three-start median was 7.891 ms to dashboard and 8,868 KiB idle RSS. All eight PTY suites passed. Each stress run exercised 600 cycles and 3,600 resizes. [Benchmark method and measurements](CONVERSATION.md#release-benchmark)
- Next checks include physical Termux taps, native copying, Windows terminal cleanup and memory use when many very large outputs are open. Tool history follows the contents of saved checkpoints. The current session keeps the expansion state in memory.

## 2026-12-31 · Phases 8–10 follow-up on stalled reads and disappearing replies

**Status**  Fixed and exercised on Linux. The hosted DeepSeek service was not used in these tests.

- Reproduced a stall after a directory listing in the previous release with a scripted DeepSeek stream. The SDK had missed the greeting and whole-project phrasing. The UI also cleared the current preview before deciding whether to retain it.
- `crates/exoflow-sdk/src/turn.rs` routes complete instructions such as `hi read whole project` and `paki basahin mo ang buong project` to the existing bounded SDK scan. Exclusions, refusals, additional instructions and workspace protections still apply.
- `src/terminal/chat.rs` preserves the visible introduction with a valid tool call. Retry announcements appear once in the active transcript. After a stalled inspection, the main agent can request a plain-text report with tools disabled within the existing step budget. A directory listing alone provides no evidence about file contents.
- `src/terminal/mod.rs` finalizes the preview and selection in one event, keeps visible partial text above an error and collects completed history queued before shutdown. Incomplete responses stay out of saved model context. `activity.rs` names the root directory in the [tool row](tool-tree.png).
- The regression suite in `src/terminal/chat.rs`, `project_test.rs`, `snapshots.rs`, `mod.rs` and `tests/deepseek_pty.py` covers malformed calls, repeated announcements, selection, errors, interrupted streams and saved replies. The local HTTPS test used one request for the small project, two for a larger project after an invalid action and four for the stalled listing including its final report.
- Two Linux runs passed formatting, workspace check, strict Clippy, 216 app tests, 76 SDK tests, the directory and ExoMotion integrations and release builds. The exact prompt read 17 local text files, 126,631 bytes and skipped two entries in the offline regression. The release is 13,760,192 bytes. See [provider recovery](PROVIDERS.md#continuing-after-an-announced-action) and [conversation behavior](CONVERSATION.md#storage-and-rendering).

## 2026-12-31 · Phase 9 follow-up on conversation tables

**Status**  Implemented and tested on Linux.

- The old renderer joined fields before wrapping. A long description then started at the left edge of the next line. The [responsive table renderer](../../src/terminal/render/table.rs) measures terminal cells and wraps each column independently. Wide records stack when space runs out.
- The conversation renderer, history layout and shared box module now draw themed headers, aligned file counts, path segments and ASCII borders. The chat prompt describes the optional title tag. The legacy control parser ignores actions inside tagged tables.
- Regression tests cover both user examples, title tags, pasted continuations, inline code, emoji, combining marks, theme colors, streaming and reflow. Ratatui frame assertions passed at 32, 40, 60, 80, 100 and 120 columns. See the [format and captures](CONVERSATION.md#responsive-tables). Physical Termux verification remains deferred.

## 2026-12-31 · Phases 8, 10, 11 and 23 follow-up on ExoLlmAI

**Status**  Linux release verified with a local ExoLlmAI service and scripted loopback coverage. Physical Android and Windows remain open.

- The selected models had no native tool capability. Chat-only upstreams also received structured tool history that they could not reliably interpret. The SDK now offers a validated standalone JSON protocol and projects prior results as untrusted text only for those ExoLlmAI models. Native tools retain their wire format. Both paths use normal permission checks.
- The SDK stream decoder accepts JSON replies and typed content, hides thinking, and retries one clean empty generation with streaming disabled. It preserves subsequent API errors and does not replay interrupted calls. Changes are in the SDK API, tool text and provider modules.
- The SDK turn policy and terminal chat, folder and worker modules now handle greeting resets after a project read. Only a stalled whole-workspace request can give a bare “all” or “lahat” this meaning. Permissions for an external folder never carry forward. A failed summary leaves the actual local inventory available.
- The SDK config and ExoLlmAI modules and the terminal context, events, model picker and status code use matching catalog or model details to set the window. Verified ExoLlmAI windows can reach 256,000 tokens. Exocore free profiles use separate declarations capped at 128,000. DeepSeek retains its 20,000-character constraint.
- Both full runs passed 226 application and 85 SDK tests, workspace check, strict Clippy, formatting and a locked release build. The separate directory scan read 17 files and 126,631 bytes. The disposable ExoMotion stdio test discovered 89 tools and produced 3,286 changed pixels. All nine Linux PTY suites passed, including the [new model test](../../tests/exollmai_pty.py).
- Two opt-in live tests passed on a saved local Kilo Auto Free profile. One ran a real SDK read and verified an unpredictable file label. The other supplied the greeting exchange, scanned a disposable two-file project once and verified the project name in the answer. Neither sent the user's source files. No window was verified for this live route. The 256,000 cap and forced empty-stream retry were tested with loopback fixtures. See [provider checks](PROVIDERS.md#reproducing-the-project-checks).
- The Linux binary grew from 13,760,192 to 13,858,640 bytes. Median startup measured 8.228 ms, idle RSS 8,992 KiB and idle CPU 0.0% at kernel tick resolution. Long-session behavior on live providers and actual 256k input throughput still need verification.

## 2026-12-31 · Phase 17 follow-up on local editor discovery

**Status**  Implemented and tested on Linux.

- The chat path used to prompt again for the connection even after an explicit `@exomotion` mention. The chat and plugin health modules now share the exact local editor check for `http://127.0.0.1:20343/mcp`. Server verification, timeouts, cancellation, disabled plugins and access controls for individual actions remain active.
- The [HTTP regression](PLUGINS.md#exomotion) used ExoMotion's embedded server in a disposable library. Ask and Workspace completed discovery with no connection dialog and then allowed denial of a project query. A release PTY trial with a scripted provider saw 28 shortlisted tools with the editor running, and a clear unavailable message with the server stopped. Neither trial opened a permission modal for the connection.
- Formatting, workspace check, strict Clippy and 312 workspace tests passed. Third-party connections retain their existing approval policy. Editing over HTTP and physical Termux remain untested.

## 2026-12-31 · Phase 9 · Themed creation previews

**Status**  Implemented and tested on Linux.

- The expanded result renderer classified every creation as a diff. The SDK actually returns numbered source when creating a file. The [detail renderer](../../src/terminal/render/details.rs) now uses the extension when the language is missing, preserves the numbered gutter across soft wraps and highlights source in the transcript palette. The shared lexer distinguishes JSON keys from values. Edits and overwrites keep diff coloring.
- [Snapshots](../../src/terminal/snapshots.rs) created a real HTML file through the SDK, expanded it in the terminal and checked theme changes, resize and syntax disabled. HTML, JavaScript, CommonJS, CSS and JSON cases covered widths 32, 40, 60, 80, 100 and 120. The initial assertion used the dashboard color. The corrected test checks the actual transcript theme.
- [Exocore desktop](syntax-exocore-80.png) · [Exocore narrow](syntax-exocore-32.png) · [GitHub Light](syntax-github-light-80.png). The 32-column capture uses a Linux test terminal. Physical Termux remains deferred.

## 2026-12-31 · Phases 8, 12 and 18 · Local tools and background jobs

**Status**  Implemented, with live and scripted checks on Linux.

- A live ChatGPT - Free trial stopped before invoking a tool. The provider sent a read and a job listing in a single JSON object enclosed by an escape tag. The classifier rejected the wrapper as surrounding prose. The endpoint now recognizes an exact complete wrapper before validating against the active schemas. Fragmented SSE, JSON, ambiguous responses and malformed batches have regression coverage in the [SDK adapter](../../crates/exoflow-sdk/src/api.rs).
- The live catalog follows old history. The controller distinguishes a failed command from missing file tools. The [turn driver](../../src/terminal/chat.rs) can request one correction and retains the existing step cap, approvals and cancellation. Two successful live retries called read-exocore and cshell-exocore and returned the random label of a synthetic file and zero running jobs. The debug run took 8.2 seconds and the installed release took 11.1 seconds.
- Added the typed [job protocol](../../crates/exoflow-sdk/src/tools/jobs.rs). The [terminal manager](../../src/terminal/jobs.rs) owns both manual and assistant jobs. Assistant access is limited to jobs started by the main assistant in the current conversation. Plan and Read only exclude the schema. Stop takes a job number and has no PID fallback.
- The [managed terminal trial](../../tests/cshell_pty.py) verified real process ownership, permissions, UI inspection, output and cancellation. The [HTTPS trial](../../tests/chatgpt_pty.py) scripted the false access claim and wrapped actions. It created and ran a disposable Python shop, verified actual HTTP bodies at both routes, read logs and confirmed process exit. Live model decisions to start or stop a service remain unverified.

## 2026-12-31 · Phases 5, 8, 12 and 23 · Active follow-ups

**Status**  Implemented on Linux.

- The previous queue only ran after the assistant stopped. A full queue cleared the new draft and a turn could finish during a replacement. The [terminal input handler](../../src/terminal/mod.rs) now keeps the draft, waits for edits and modal interactions, pauses on cancellation and prevents queued work from following a conversation switch.
- The [turn driver](../../src/terminal/chat.rs) requests one waiting message after a complete tool batch. The UI records the user message only after a successful handoff. Without another tool step, the next message starts a separate turn. Explicit mentions, scoped folder reads and goal runs keep independent request setup. The queue is in memory until delivery. The delivered prompt joins normal session and input history.
- The initial bounded DeepSeek projection lost the original instruction and both labels from a 1,202-line read when a follow-up arrived. The [message budget](../../crates/exoflow-sdk/src/api/free_budget.rs) now reserves all active user instructions before choosing previews. The SDK regression covers two oversized Unicode results, retained ordering and rejection of a user instruction that cannot fit.
- The [queue PTY test](../../tests/queue_pty.py) covers both direct insertion and a plain answer followed by queued work. Both passed ten successive debug trials. [Frame at 53 columns](queue.png). Snapshots from 32 through 120 columns verify the count and continued draft editing.
- The SDK's normal tool preview cap stored the tail of the 1,202-line output in a separate artifact. A 902-line trial isolated the provider limit. The old projection only included the follow-up. The new projection used 20,000 UTF-16 units and contained the original objective, both markers and the follow-up in order. The terminal test checks the pre-compaction messages in the saved checkpoint.
- Formatting, locked workspace check, strict Clippy, release build and 325 Rust tests passed. Explicit local file and ExoMotion regressions passed separately. The Linux release grew from 13,862,448 to 13,943,568 bytes. The three-run median time to dashboard was 7.651 ms, idle RSS was 9,132 KiB and first output after a slash took 0.442 ms. The 600-cycle PTY run included 3,600 resizes and peaked at 9,304 KiB. A loopback ExoMotion connection listed 28 relevant tools and handled a stopped editor without a connection approval dialog.
- Follow-up work includes physical Android touch and Windows runtime checks. Background processes stop on application exit. A queued instruction that still cannot fit the model's verified budget requires a shorter prompt.
- All 12 release PTY suites passed together. The second stress run finished in 27.22 seconds with a 9,264 KiB sampled peak. The installed launcher resolves to the release executable. See the [development report](EXOFLOW_DEVELOPMENT_REPORT.md) for test scope and performance.


**Linux implementation complete. Live round trip limited by provider quota.**

- Remaining verification includes a live file read after quota renewal, other models, image inference, full context windows, Windows and physical Android. No reset time was available.

## 2027-01-01 · Native app UI refresh

**Implemented in the Rust client. Device testing remains open.**

- Updated the home screen, Kitsu animation, composer, model picker, usage, chat drawer, appearance and searchable settings in `exoflow-app/src/native/view.rs` and its `view/` modules. The existing TUI, localhost protocol, Ubuntu installer, providers and permission policy are unchanged.
- Updated `exoflow-app/tests/native_gui.py` and Rust interaction tests. Formatting, locked check, strict Clippy, six UI tests, the guest installation test and a Linux GUI session passed. Android package verification and the QEMU guest round trip passed. The Windows x86-64 archive passed structural checks.
- [Screenshots, test commands, performance and limitations](native-ui/README.md). Next, verify Android touch targets, keyboard insets, background and foreground transitions on an ARM64 phone, then the Windows UI on a Windows host.

## 2027-01-01 · App appearance, Kitsu and device connections

**Local test build 4005** · [Gallery, measurements and reproduction](ui-2027/README.md) · [Pairing](PAIRING.md)

- Updated the native Rust client under `exoflow-app/src/native/view/`. The new `appearance.rs` keeps Original and 2027 independent of Syntax. The pinned code preview remains open through selection. The app stores both preferences locally. The standalone TUI has no source changes.
- Added the Rust Kitsu sprite and launcher generation in `fox.rs`. Updated chat, runtime controls, the workspace browser and plugin navigation. Removed the drawer’s Terminal entry.
- Added global Markdown notes in `memory.rs` and the optional HTTPS session client in `devices.rs`. The Android bridge reads token or certificate text on explicit Paste taps. A connected peer can submit proposals for host review. The main session stays with the local TUI.
- Updated the Linux launcher icon script, Android resource, Rust interaction tests, native GUI tour and HTTPS host fixture. Formatting, locked check, strict Clippy, 17 app tests and the Ubuntu installation test passed. The checked ARM64 APK ran its Bash and authenticated TUI round trip under Linux QEMU. Windows passed cross-compilation and ZIP checks.
- Next, verify an upgrade on an ARM64 phone, Android keyboard, clipboard and notification behavior, pairing across two devices, and native Windows execution. Pairing currently supports manual entry and one in-memory peer.

## 2027-01-01 · Native sunset interface and official icon

**Build 4007** · [Screens and measured Linux results](ui-2027/README.md#sunset-test-build-4007) · [Wide window](ui-2027/2027-wide.webp) · [Phone-sized chat](ui-2027/read.webp)

- The app uses the supplied green fox for the Android launcher, Linux desktop entry, native window and Windows executable. The separate Rust mascot draws reactions while the runtime reports its actual activity. Packaging scripts verify the resized artwork. Android notifications keep their monochrome glyph.
- In `exoflow-app/src/native/view`, `sunset.rs` paints the app-only theme. `chat/markdown.rs` and `chat.rs` render fenced code, per-block copy and message actions. `alerts.rs` separates system messages from chat. The composer, header, model picker, usage, workspace, memory, appearance and history views adapt to the window. Original remains the default.
- The drawer uses authenticated history actions in `exoflow-tui/src/terminal/runtime.rs`, `runtime/snapshot.rs` and `session.rs`. Archive, restore, rename, selection and confirmed deletion were tested with disposable conversations through `exoflow-link/tests/runtime.rs`. Delete refuses unrelated backup files. The app copies code through the desktop clipboard or the Android activity bridge.
- Formatting, locked checks and strict Clippy passed. TUI workspace tests passed 350 with 7 ignored. The release app suite passed all 33 including HTTPS device and Ubuntu installation checks. The two link tests passed. The guest round trip also passed under QEMU from the signed ARM64 debug APK. The GUI walkthrough used Linux Xvfb and scripted provider replies with real file operations. Screenshot dimensions describe Linux windows.
- Next device checks include physical Android installation and upgrade, touch, clipboard and service behavior, and running the Windows portable package on Windows. The APK remains private. No live model inference or public distribution was part of this validation.

## Native interactive replies and New Year 2027 · test build 4008

- Updated the app-only model instructions, runtime snapshots and compaction metadata in `exoflow-tui/src/terminal`. Automatic and manual reports share a typed event. Restoring a saved session recovers the latest report without re-running its tools.
- Updated `exoflow-app/src/native/view` with a validated card parser, charts, study controls, math notation, expandable notes and app-local interactions. The Original theme uses gray controls. A short native New Year scene replaces the sunset. The terminal theme is unchanged.
- [Screens, supported controls and reproduction steps](interactive/README.md). The app's model can use cards directly in a reply. Model-selected cards are optional. The user does not need to type a new command.
- Both Rust projects passed formatting, locked checks and Clippy with warnings denied. The TUI workspace passed 351 tests with 7 ignored. The release app passed 43 tests and the Ubuntu install verification. The TUI PTY suite exercised all four model IDs, a real local read and saved history migration with scripted HTTPS replies.
- One live DeepSeek V4.1 Flash Free prompt produced a purple interactive math lesson. Replaying its data in the packaged Linux app and dragging the height from 3 to 5.8 changed the calculated hypotenuse from 5.000 to 7.046 with a fixed base of 4. The quiz opened on a separate tab with no second model request.
- Linux x86-64 binaries measured 17,104,400 bytes for the app and 15,809,912 bytes for the TUI. The combined DEB measured 10,711,960 bytes. The x86-64 Windows ZIP measured 17,316,483 bytes and passed PE and archive checks. Windows execution remains untested.
- The ARM64 debug APK measured 46,196,361 bytes including Ubuntu. Package inspection, signature, alignment, 723 ELF mappings and 2,760 image entries passed. The extracted Ubuntu TUI passed the authenticated guest round trip under Linux QEMU. Android installation, touch, service lifecycle and notifications need device testing. The local APK includes private provider routing and is for private testing only.

## Native Notebook, permissions and effort · test build 4009

[Guide and screenshots](notebook/README.md) · [Desktop lesson](notebook/study-desktop.webp) · [Narrow lesson](notebook/study-phone.webp) · [Saved note](notebook/notebook-reader.webp) · [Approval](notebook/permission.webp)

- The SDK used to reject a group when the model added an introductory question. The question parser now preserves the introduction, validates each choice and provides actionable format errors. The TUI handles these questions independently of write approvals. Its runtime exposes a redacted approval preview, session-scoped access confirmation, supported effort levels, study intent and reversible workspace file removal.
- The native app adds a Notebook drawer, explicit note saving and a shared Markdown and card reader. The reader highlights headings, list markers, emphasis and code. Plain lists support local review and multi-section prose supports disclosure. The composer offers effort and inline approval. Workspace file removal requires confirmation. New Year fireworks repeat while active.
- The Linux GUI test saved and reopened an interactive note, cancelled full access, denied a shell request and restored a trashed file with its original contents. An additional DeepSeek V4.1 Flash Free response in Tagalog rendered with expandable sections, JavaScript, a flow diagram and a quiz. The scripted UI tour also covered the four built-in models, tool inspection, resize, reconnect and compaction. After four seconds the welcome screen still showed changing pixels in the fireworks area.
- Linux x86-64 packaged binaries measured 17,216,160 bytes for the app and 15,853,000 bytes for the TUI. The combined DEB measured 10,769,200 bytes. One Linux software-rendered tour under concurrent build load measured 18.99% of one core for the animated welcome and 0.00% for the idle TUI over three seconds. The GUI and TUI RSS at that point were 123,568 KiB and 9,956 KiB. This is not a battery benchmark.
- The checked Windows x86-64 ZIP measured 17,382,364 bytes. The signed ARM64 debug APK including Ubuntu measured 46,270,089 bytes. Package checks covered 723 Ubuntu ELF mappings and 2,760 image entries. The extracted GNU TUI passed the authenticated round trip under QEMU. The native Android UI and Windows executables still need device tests. Local test packages only.
- Formatting, locked checks and Clippy with warnings denied passed. The TUI workspace passed 358 tests with 7 ignored. The release app passed 51 library tests and one Ubuntu integration test. The 360-pixel test checks both edges of visible text and excludes empty controls that have no text bounds.

## 2027-01-01 · Native app build 4010

[Notebook guide, captures and animated controls](notebook/4010/README.md)

- Implemented responsive fact tiles, tab selection and section numbering in the shared chat and Notebook cards. The native effort and access sheets now show the current selection with a check and an animated outline. Motion stops when unfocused or reduced. The TUI and execution policies are unchanged.
- Added single and filtered multi-select deletion in the Notebook library with a title review and stale-entry checks. Removal is permanent after confirmation. Filesystem errors during a batch can leave some entries removed.
- App formatting, locked check, Clippy with warnings denied, 54 release library tests and one Ubuntu integration test passed. Linux Xvfb exercised the packaged app with a real local TUI and temporary data. The Notebook and library flows passed, including cancelling Full access, keeping unrelated notes and deleting one or multiple notes. The card and picker layout test covers widths of 320, 360, 390, 768, 1024 and 1440 pixels.
- The Linux x86-64 DEB measured 10,813,624 bytes. Its GUI binary matches the local launcher target byte for byte. The Windows x86-64 ZIP measured 17,427,597 bytes. The signed ARM64 debug APK with Ubuntu measured 46,331,529 bytes. Checksum verification passed. APK checks covered 723 ELF mappings and 2,760 image entries. The extracted GNU TUI passed an authenticated round trip under QEMU.
- Packages are local test builds. The native GUI still needs physical Android and Windows testing, including the motion and touch controls.

## 2027-01-01 · Native app build 4011

[Settings, pets, engine lifecycle, captures and device checks](native-4011/README.md)

- Implemented the searchable settings and permission views, theme previews, pet editor, animated startup and task dock in the Rust app. The Android service now runs in a dedicated process with bounded recovery. Desktop keep-alive is opt-in. The app shares signed update verification with the TUI. See commit a2fa8bf and [update policy](UPDATES.md).
- App formatting, locked checks, strict Clippy and all 62 release tests passed, including two engine lifecycle tests and one Ubuntu integration test. Nine offline updater tests passed. The Linux GUI tour, Notebook and settings flows passed. Native layout tests cover widths from 320 to 1440. The packaged app mapped its first window in 115 ms in one Linux Xvfb run. GUI and TUI RSS were 123,672 KiB and 9,852 KiB. Both measured 0.00% of one core over three idle seconds in that run.
- The Linux x86-64 combined DEB measured 11,002,224 bytes. The Windows x86-64 combined ZIP measured 17,634,571 bytes. The ARM64 debug APK measured 46,622,345 bytes. SHA-256 checks passed. APK verification covered the matching 4010 debug certificate, private engine process, 723 Ubuntu ELF mappings and 2,760 image entries. The extracted ARM64 TUI passed an authenticated round trip under QEMU.
- Local test packages only. Windows execution, Android notifications, background survival and touch input still need device tests. Live delta distribution needs a pinned release key and accessible signed release artifacts.

## 2027-01-01 · Composer pet shortcut

- Added Change pet beside Effort. The [wide composer](native-4012/wide.webp) shows a label. The [phone layout](native-4012/mobile.webp) uses the selected pet as the button. A dimmed pet opens the gallery even when the companion is disabled. Back returns to the originating chat or Settings.
- The Linux packaged GUI changed between Pip and Kitsu from the composer at 390 and 620 pixels without sending a model request. Rust tests cover drafts and attachments during an active turn, re-enabling a disabled pet and preserving other preferences. Sixty library tests passed with one ignored. Formatting and strict Clippy passed. Android ARM64 debug build 4012 passed package verification. Touch behavior still needs a physical device.

## 2027-01-01 · Settings overview, build 4013

[Guide and native screenshots](native-4013/README.md)

- Replaced the native app's plain Settings notice with a read-only overview in the existing alert panel. The app groups the TUI snapshot into four independently expandable sections, wraps long values and shows only the presence of an API key. Terminal shortcuts stay available in a separate disclosure. This build includes the composer pet shortcut.
- The Linux packaged GUI test passed with the real TUI and temporary storage. Captures cover narrow and wide windows, expanding all, scrolling to the final group and collapsing all. The regression test also covers full access, long model identifiers, key masking, Escape and local-only interaction. Formatting and strict Clippy passed.
- All 65 app tests passed when run serially with the integration tests enabled. In parallel runs the separate local pairing test intermittently reported access denied. The settings and pet checks passed. Pairing behavior and authentication policy were left unchanged.
- Android ARM64 debug APK 46,638,729 bytes, Linux combined DEB 11,007,548 bytes and Windows combined ZIP 17,644,071 bytes. Package checks and SHA-256 verification passed. The APK certificate matches 4011. Android touch input and Windows execution have not been verified.

## 2027-01-01 · Chess and drawer shortcuts, build 4014

[Guide and native screenshots](native-4014/README.md)

- Added Notebook, Skills & plugins and Chess to chat search. The regular drawer also opens Chess. The disconnected runtime screen offers offline play.
- The native Rust app owns the rules, offline opponent, pass-and-play mode, original piece rendering, pet selection, board colors, local game saves and impact sounds. The authenticated TUI handles optional text-only model turns, validates the input format, limits response size and time and rejects unlisted moves.
- All 78 app tests passed, including Ubuntu image verification and disconnected two-player play at multiple window sizes. The archive test now targets the rendered chat row and action label after the drawer changed. Strict app Clippy and formatting passed. The TUI library passed 255 tests with four environment-specific checks ignored. The Ubuntu ARM64 TUI passed the authenticated round trip under QEMU.
- The Linux package passed the isolated GUI chess workflow with a scripted provider. Offline play made zero model requests. The model game made one request and reloaded after restart without repeating it.
- Local test artifacts passed package and checksum checks. Android ARM64 debug APK 46,782,089 bytes, Linux combined DEB 11,101,212 bytes and Windows combined ZIP 17,750,527 bytes. The debug APK matches build 4013's application ID and certificate. Keep the local provider build private. Physical Android, Windows execution, physical audio and live provider behavior remain unverified.

## 2027-01-01 · Mini Games, build 4015

[Guide and native screenshots](native-4015/README.md)

- Replaced direct Chess entries in the drawer, search shortcuts and offline runtime screen with one local game library. Chess uses its existing save location and a passive board preview. The grid adapts to the window and catalog size.
- Verified the Linux package with the isolated chess workflow. The library showed the correct position after restarting the app. Returning from Chess to Mini Games and then to the drawer produced identical captures of the two original screens. Unit tests cover keyboard navigation, the full-card launch target, drafts, offline play and resizing.
- All 79 app tests passed on rerun. The existing remote pairing test reported access denied on the first run. No pairing or TUI code changed. Strict app Clippy and formatting passed.
- Package checks and SHA-256 verification passed for the ARM64 debug APK (46,786,185 bytes), Linux combined DEB (11,103,940 bytes) and Windows combined ZIP (17,753,595 bytes). Android signing identity matches 4014. Android and Windows device testing remains open. Keep these local test packages private.
