# ExoFlow development report

> For the current native client and Ubuntu backend, see [split runtime](SPLIT_RUNTIME.md). The report below describes the earlier terminal work.

See the [native Rust migration report](NATIVE_MIGRATION.md) for the shared core, desktop and Android packages, screenshots, current platform support and release limitations. [All 44 slash commands](COMMANDS.md) are maintained separately.

## Terminal baseline before native migration

Exocore Organization · Linux x86_64 · Rust 1.100.1 · 31 December 2026

**Linux release built and tested.** The work covers phases 0–30 with open integrations and platform tests listed below. [Phase log and roadmap](EXOFLOW_DEVELOPMENT.md) · [39 commands and eleven aliases](COMMANDS.md) · [Storage](STORAGE.md) · [Model setup](PROVIDERS.md) · [Plugins](PLUGINS.md)

## Run locally

On Linux, run `exoflow` from the project directory. From the checkout, use `target/release/exoflow --storage` to print the data, private and provider paths, `target/release/exoflow --convo` to select a saved conversation or `target/release/exoflow` to start the terminal. Launch from the project you intend to edit. A saved conversation cannot silently change that workspace. A user without a valid name gets setup before the session picker.

Provider registrations, saved URLs and encrypted keys live under `~/exocore/exFlow/`. Sessions, settings, memory and the local credential encryption key stay under `~/exocore/exoflow/`. The project key separates workspace memory and managed skills. The private provider bundles on this computer are intentionally absent from Git. A fresh checkout can register providers using `/models`.





## Desktop follow-up

- [Follow-ups](CONVERSATION.md#send-a-follow-up) can join an active task at the end of a complete batch of tool results. Press Enter to queue and Ctrl+Q to edit, reorder or remove pending messages. Pending messages are held in memory. Delivered messages are saved with the conversation.
- [Source previews](CONVERSATION.md#source-previews) highlight numbered HTML, CSS, JavaScript and JSON in the current theme. Wrapped lines stay under the source when space permits.
- The legacy [ChatGPT - Free adapter](PROVIDERS.md#chatgpt---free-tool-recovery) recognizes the complete escape-wrapped tool envelope observed in live traffic. Models can use [managed background terminals](COMMANDS.md#working-on-a-task) through the main agent. Its job list is limited to assistant jobs from that conversation.

- [Tool history](CONVERSATION.md) now collapses adjacent calls to one row. Click the row to inspect individual results. F6 enters keyboard navigation. Ctrl+O, Enter and the arrow keys work on the focused item.

- `/new` saves the current conversation before switching to an empty chat. Return with `/convo`. The workspace and previous prompt recall stay available.
- `/access full` enables tool execution without repeated permission prompts for this run, including workers, managed jobs and tools from explicitly mentioned, enabled MCP servers. Use `/access ask` to restore prompts.
- Search by display name, local profile ID or upstream ID in `/models`. Enter on an ExoLlmAI catalog entry saves and selects it immediately. The next user message is the first chat POST. Manual `/models add` registration still validates streaming.
- ExoLlmAI discovery and main chat can request a masked key after HTTP 401 or a missing credential. Matching model names on different servers get separate provider IDs. ExoLlmAI and custom profiles now reuse encrypted credentials across restarts. Custom registrations accept a masked key or an environment variable reference. The separate FreeLLMAPI source was removed. [Model setup and recovery](PROVIDERS.md#exollmai-v1)
- The home panel stays above the transcript while there is room for both. It uses a white fox with Exocore green ears, tail and hoodie. Click a visible tab or shortcut with terminal mouse reporting enabled. The former separate model strip stays removed.
- The footer reserves a gap between usage and the model. The theme picker puts code above its choices. The exit summary shows elapsed time, tool counts when present and a resume command sized to the terminal. A failed save suppresses the resume command.
- Enter completes a prefix such as `/b` to `/btw `. Type the question and press Enter again. Typing `@exo` searches enabled plugins and skills. Dragged paths receive a separator where needed. A mode switch during a response applies to the next turn.
- [Exocore tool names](PROVIDERS.md#exocore-tool-names) appear in prompts, API schemas, permissions and worker histories. The SDK accepts both legacy and current spellings. JSON actions and copied transcript markers are handled separately from ordinary replies.
- The SDK recognizes a direct folder request and can start the local read before model inference. The default policy asks for access to an eligible external directory for the current turn. Expand the folder result to see the local file inventory. The provider receives bounded excerpts and the count. Offline checks with `hi read whole project`, `can you read all` and an explicit path each scanned 17 text files (126,631 bytes) in the actual skills-main folder, skipping two entries. No files were sent to an external provider in this check.
- The general agent loop requests a correction after an announcement without a usable action. Workers continue after tool results, report blockers and release individual slots when finished. [Behavior and limits](PROVIDERS.md)
- Use `/plugins mcp` for MCP management. The standalone command was removed. `/plugins` shows the local catalog and actual service status. The effort selector uses declared levels or labeled profiles. The usage tab shows recorded activity and keeps missing provider limits unknown.
- [Responsive tables](CONVERSATION.md#responsive-tables) use aligned columns, independently wrapped paths and descriptions, and stacked records at phone widths. The title wrapper is optional.
- [ExoLlmAI](PROVIDERS.md#exollmai-tools-and-response-recovery) supports native tools, validated text requests and one retry on empty generations. A supported window can reach 256,000 tokens. Unknown windows use 16,384 unless configured.

## Delivery by phase

Phases | Implemented and checked | Remaining evidence or limitations
---|---|---
0 | Source audit, integration contracts, baseline measurements and roadmap | The original remote images and videos were unreachable. The later attached screenshots and local references informed the terminal revisions. Video behavior remains unverified.
1–5 | Responsive dashboard, native half-block fox, shared surfaces, theme picker, color fallbacks, operation shimmer, selection and modal routing | Some legacy card formatting remains. Physical touch selection and platform clipboard integration need device checks.
6–7 | Atomic profiles, recovery, session search, prompts, checkpoints, reset, shared slash palette and status | Restored folders stay under launch authority. External backups, independent provider bundles and externally supplied credentials are outside reset.
8–9 | SDK validation, tool reports, permission checks, bounded output, artifacts, nested tool history, command highlighting and diff rendering | General parallel scheduling is limited to worker execution. Large artifacts may need a local file viewer.
15–17 | Local marketplace, install approval, scoped mentions, stdio and HTTP MCP, startup checks and real editor operations via stdio | Remote catalogs, OAuth, full skill directories and edits through the HTTP editor transport remain open.
18–21 | Managed terminals, worker scheduling and inspection, independent side questions, modes, bounded goals, editor launch, file mentions and Git diff | No desktop IDE run. Worker writes are serialized. No worktree isolation or persistent background job logs.
22–25 | Capability-gated effort, behavior profiles, context budgeting, recoverable structured summaries, persistent task dependencies and opt-in suggestions | Token estimates use serialized bytes when usage is missing. A single oversized turn can block safely. Live summary quality and reported worker completion require review.
26–30 | CPU, RSS and frame measurements, bounded streaming producers, release-size tuning, shared access policy, regression suites, terminal captures | High-volume text is bounded. The control channel remains unbounded. Long-duration stress tests and non-Linux runtime verification remain open.

## Verification

- `cargo fmt --all -- --check`, `cargo check --workspace --locked`, `cargo clippy --workspace --all-targets --locked -- -D warnings` and `cargo build --release --locked` passed.
- The [mouse and keyboard test](../../tests/conversation_pty.py) restored 20 commands and clicked the edges of group and child rows in four color modes. [Linux job control](../../tests/suspend_pty.py) exercised SIGTSTP, Ctrl+Z, SIGCONT, SIGTERM and normal exit with mouse capture enabled and disabled.
- All 13 Linux PTY suites passed against the release executable. They cover 38-column model search, selection, Thinking preferences after restart, onboarding, new chat and restoration, masked key entry and cancellation, absence of the test secret from saved files, temporary Full access and restart, Ctrl+C, idle resize, task dependencies, preferences, mention completion, folder drops, consent, offline SDK reads, the resume command, optional plugin failure, search, install approval, toggle and removal, managed commands and reset. An earlier check with a disposable copy preserved 42 session IDs and 55 prior prompts. Original modification times were unchanged.
- The ExoMotion stdio test discovered 89 tools. It created a temporary 640 × 360 project, edited a layer, applied blur, moved to frame 30, exercised an error and reopened saved state. The rendered comparison showed 3,286 changed pixels. [Verified preview](exomotion-preview.png).
- The SDK tests used real request builders and simulated HTTP responses to check 401 recovery, key isolation, cancellation, malformed catalogs, bounded retries and validation requests. A new Linux process reopened the encrypted store and built authenticated requests for ExoLlmAI and all four custom protocols. The first ExoLlmAI POST in both processes contained the selected upstream ID, tools and user prompt. Reasoning-only, malformed JSON and SSE fixtures covered activity reporting, suppression and tool isolation. A separate PTY test verified the saved URL picker and scoped reset. The ExoMotion HTTP check used the embedded editor server on loopback. Discovery completed without a connection dialog and the proposed project query was denied in both Ask and Workspace. The editing test used stdio.
- The [DeepSeek - Free terminal test](../../tests/deepseek_pty.py) ran twice against an isolated HTTPS server. Each run saved 72,445 characters of real tool results across four file reads, report creation and verification. The largest request reached exactly 20,000 UTF-16 units. Automatic compaction ran after the answer without a follow-up. The next question retained the preceding answer. Manual and automatic summaries each handled a three-fragment Unicode transcript. The test verified rollback on an incomplete summary and restoration into a separate conversation. SDK tests also simulated the provider's length error and checked the smaller retry.
- The [tool PTY test](../../tests/tool_pty.py) drove the actual release over loopback HTTP. Its scripted Chat and Exocore servers sent split SSE tool arguments on 90- and 38-column terminals. Both requested creation, a tree, a glob, a content search, an edit and a read. The test checks the returned evidence, final HTML, history and absence of protocol text. It also opens the last file result through keyboard navigation.
- The [Rust project trial](../../src/terminal/project_test.rs) uses scripted provider decisions. The compiler ran a generated CLI that initially returned 77 for 7 and 11. The agent applied a targeted edit and rebuilt it. The corrected CLI returned 18 and independently returned 9 for 10, −4 and 3. Refusing the initial write left the project empty.

### ChatGPT - Free and follow-up trials

The [queue test](../../tests/queue_pty.py) checks the exact order and number of messages in the next provider request, the final terminal frame and the saved session. One run adds an instruction after a real file read and the other waits for a plain answer. Both paths passed ten consecutive debug runs. A third test adds a follow-up during a 902-line read on the DeepSeek text adapter. The projected message contained the original objective, first and last markers and the follow-up in order. Automatic compaction saved the original messages in a checkpoint.

The [job test](../../tests/cshell_pty.py) launched a real child in the workspace, read a unique marker from its output, inspected the same job through the terminal menu and verified process exit. The [ChatGPT adapter test](../../tests/chatgpt_pty.py) scripted a false file-access claim and subsequent wrapped actions over loopback HTTPS. It created a disposable Python shop server, checked the responses and content types at `/` and `/api/products`, read the access log and verified shutdown. The provider decisions in these two tests were scripted.

Live ChatGPT - Free initially failed to dispatch two wrapped actions. After the parser repair, the service selected `read-exocore` and `cshell-exocore` on a synthetic workspace. Its answer included the exact random file label and zero jobs. This check did not ask the live provider to execute shell commands.

### ExoLlmAI trials

The [terminal suite](../../tests/exollmai_pty.py) used a scripted loopback server and a disposable workspace. Both the native and text-only paths completed one real read and saved the answer. A completed stream containing only reasoning triggered exactly one non-streaming retry. A model advertising 262,144 tokens showed a 256,000-token limit in `/context`.

A real local ExoLlmAI service routed two tests through Kilo Auto Free. The [SDK test](../../crates/exoflow-sdk/tests/exollmai.rs) verified the model requested a read, then returned a newly generated label from the file. The terminal turn test started with a greeting in history, asked to read the whole project and confirmed a single scan and a response naming the synthetic project. The live route supplied no verifiable context window. Full-window throughput, other live models and failure rates remain unmeasured.

### Earlier live trial on the legacy DeepSeek adapter

The first attempt stopped before a file was created. The second created files but returned a simulated read transcript. After changing the way ExoFlow sends tool history, a fresh Linux debug run in an isolated workspace produced two successful `create-exocore` actions and two successful `read-exocore` actions followed by a final answer. The terminal contained no raw tool requests. The verification script checked the saved HTML and CSS against both read results. Chromium rendered the linked stylesheet, heading and requested background.

![Live trial website rendered in Chromium](rain-garden.png)

A separate read trial on synthetic files requested a path outside the workspace, which the SDK blocked. A later edit trial stopped when the service reported its daily message limit. No further live DeepSeek requests were made. The subsequent folder summary, Linux input, message size and automatic compaction changes were tested locally. Live behavior of all tools and reliable completion across repeated provider turns remain unverified.

## Performance

The [conversation benchmark](CONVERSATION.md#release-benchmark) compares the grouped renderer at `eca2d0a` with `e7b12e6`. A 10,000-call batch now occupies one collapsed row. The median redraw fell from 2.151 ms to 0.420 ms and the first draw fell from 10.741 ms to 0.638 ms. The full batch took 39.675 ms to process, up from 38.031 ms. The follow-up and managed jobs build is 81,120 bytes larger than the preceding local editor build.

### Whole application

These medians compare the previously measured baseline executable from 0fee8c9 with the current Linux build measured using [the same PTY harness](../../tests/measure_pty.py). Each uses three fresh 100 × 32 TrueColor terminals with disposable returning-user profiles. The original audit measurements remain in the development log.

Metric | Baseline | Current
---|---:|---:
Release bytes | 17,067,008 | 13,946,720
Idle RSS | 5,156 KiB | 9,272 KiB
Peak RSS sampled by idle | 5,156 KiB | 9,272 KiB
Startup to dashboard | 7.255 ms | 8.871 ms
Slash to first output byte | 0.246 ms | 0.230 ms
Idle CPU over 1 second | 0.0 % | 0.0 %
Provider streaming latency | Unavailable | Unavailable

Startup includes a 3 ms quiet interval. Redraw latency measures the first output byte. CPU is limited by kernel tick resolution. These short samples do not measure peak usage during a live model turn or a full worker workload. The smaller binary came with higher idle RSS. The Linux binary meets the 1–30 MB size target.

## Safety and follow-up

The default Ask mode prompts before sensitive tools. Workspace also permits targeted edits and creation. Read only and Plan prevent modifying tools. Shell commands run with the OS account's privileges. Full access lets the agent run those commands without asking until the application exits or you change the mode. Plan still restricts tools. Reset, third-party installation and structured questions retain their own dialogs. Redaction is best effort. Never put credentials in conversation text, workspace instructions, command arguments or shared memory. Use the masked field or a credential environment variable. The encrypted file and local key remain accessible to processes with the same OS privileges. [Storage details](STORAGE.md#provider-connections)

Android and Termux are [deferred](ANDROID.md). The reminder is in [.reminder/android](../../.reminder/android). Windows uses `%LOCALAPPDATA%\Exocore\ExoFlow\`. Its Rust target and runtime were unavailable for verification. Real HTTP integrations, extended usage under memory pressure and native device behavior remain the largest release risks.

## Rendered terminal captures

The test backend records terminal cells for a temporary profile. The chat frame exercises the reading state using a test message. This profile has no request history, so the activity charts are hidden. The narrow captures use Linux terminals at phone widths. The model search uses a synthetic catalog so no real accounts appear. It does not verify a physical phone or live provider connection.



![Queued follow-ups above an editable draft](queue.png)

![Expanded created HTML with Exocore syntax coloring](syntax-exocore-80.png)

![Desktop dashboard, 100 columns](desktop.png)

![Chat while reading, 53 columns](chat.png)

![Project tables at 80 columns](table-80.png)

![Stacked records at 40 columns](table-40.png)

![Collapsed tool calls in the conversation](conversation-after.png)

![Expanded command on a narrow terminal](conversation-40.png)

![Real SDK directory listing in the test terminal](tool-tree.png)

![Plugin mention completion](mentions.png)

![Session status](status.png)

![Usage](usage.png)

![ExoLlmAI name search, 38 columns](model-search.png)

![Thinking preferences, 38 columns](thinking.png)

![Effort picker](effort.png)

![Plugins](plugins.png)

![Narrow syntax preview](theme.png)

![Access menu, 90 columns](access.png)

![Masked ExoLlmAI key prompt, 53 columns](exollmai-login.png)

![Custom provider key entry, 53 columns](custom-login.png)

![Narrow dashboard, 38 columns](mobile.png)
