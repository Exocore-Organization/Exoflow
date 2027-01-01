# Model connections

Run `/models` and type to [search installed models](model-search.png). You can also type inside a source or an ExoLlmAI catalog. Search matches all words across display names, upstream model IDs and local profile IDs. Paste works in the search field. Use ↑ and ↓ to move, Enter to switch, Ctrl+U to clear, Esc to clear or go back, and Ctrl+C to close. Use `/models search coder` to start with a filter or `/model custom/<name>` for an exact installed ID.

Switching saves the selection for new chats and the current conversation. The next message uses that model and the existing conversation context. Start a fresh chat with `/new` before sending if the new provider should not receive the previous conversation. An explicit `--model` takes priority when resuming a session.

Only **manual custom registration** with `/models add` sends a short test request that may use provider credits. A complete response saves and selects the profile. Use Esc to cancel.

```text
/models add <name> <protocol> <endpoint> <model> [key | EXOFLOW_KEY_NAME | -] [tools]
/model custom/<name>
```

Use a name made of letters, digits, periods, underscores and hyphens. Supply the full POST URL. HTTPS is required except on loopback. Choose a protocol from the table below. Add the final word `tools` only if the server accepts native function schemas.

- Omit the credential argument or type the literal word `key` to open the [masked key field](custom-login.png). Enter the secret there. Never paste a secret into the command or a URL.
- Press Enter with a blank field or use `-` to try the previously saved key, if any, or connect without a key. HTTP 401 opens the masked field again.
- To use an environment variable, supply its name beginning with `EXOFLOW_`. The variable value is read at request time. A replacement entered manually after a missing or rejected credential is saved for that profile.

ExoFlow saves a custom profile and its manually entered key after the streaming validation succeeds. To change a key, run the registration again with the same name, protocol, endpoint and model. Select a registered profile with `/model custom/<name>`. See [storage and recovery](STORAGE.md#provider-connections).

Protocol | Request | Tool exchange
---|---|---
chat | [Chat Completions](https://developers.openai.com/api/docs/guides/function-calling?api-mode=chat) | Function objects and tool_call_id
responses | [Responses](https://developers.openai.com/api/docs/guides/function-calling) | Function calls and function_call_output linked by call_id
anthropic | [Messages](https://platform.claude.com/docs/en/build-with-claude/streaming) | tool_use and tool_result blocks
exocore | Chat-compatible custom gateway | Chat schemas when enabled. Endpoint-specific message envelopes use the separate SDK catalog.

The custom gateway requires [streaming](https://developers.openai.com/api/docs/guides/streaming-responses) and a completion event. The decoder groups UTF-8 bytes into SSE events, accepts CRLF and multiline data fields, accumulates bounded arguments, and rejects incomplete tool calls. It does not retry a partial response. A successful validation checks text generation only. It cannot establish reasoning levels, tool reliability, price, quota or context capacity. Multimodal and stateful reasoning item replay are outside the tested contract.

## ExoLlmAI v1

Choose ExoLlmAI under `/models`. Local discovery uses `http://127.0.0.1:20087/v1/models` and leaves server bind settings unchanged. Use `/models exollmai <https-base-url> [EXOFLOW_KEY_NAME]` for hosted discovery. Press Enter on a model to save and activate it immediately. Selection sends no test prompt. The first real chat request determines whether generation is available. Run discovery again to refresh the catalog.

If discovery or the main chat endpoint returns HTTP 401, or the named environment variable is empty or missing, ExoFlow shows the server address and a [masked API key field](exollmai-login.png). Check the address before typing or pasting your key. Press Enter to retry the request, Ctrl+U to clear the field, or Esc or Ctrl+C to cancel. A rejected key returns to an empty field. Network and catalog errors appear separately.

ExoFlow saves the server URL and the manually entered key after a valid catalog arrives. The most recent hosted URLs appear under `/models` → **ExoLlmAI**. The default local URL stays behind **Local instance**. Selecting a saved connection reuses its credential across restarts. A rejected saved key is removed and can be replaced. A key entered in an older, memory-only build must be entered once more after upgrading.

ExoLlmAI uses a Bearer token scoped to the exact chat endpoint, including any path prefix. Custom credentials also include the profile name, protocol and model in their scope. Anthropic uses the `x-api-key` header. Other supported protocols use Bearer tokens.

A server can allow public discovery and still require a credential for chat. The SDK pauses the affected chat request before processing its response. It permits up to three manual key attempts per challenged POST. Only that request is retried. Tools and previous messages are never replayed as separate turns. An interrupted stream, a network error, HTTP 403 or a rate limit does not trigger another login attempt.

On cancellation before submission, the draft stays in the composer. If the composer already contains another draft, the pending prompt returns to the front of the paused queue. Use `/queue` to review it. Sending a message resumes queue processing. Workers and noninteractive commands reuse credentials that are already available and cannot open their own login dialogs.

Each provider ID identifies a specific endpoint, protocol and model. ExoLlmAI assigns a suffix when local and hosted instances advertise the same name. A refresh keeps existing IDs. For manual registration, choose a new name if you change the destination. Registration stops if the catalog is damaged or contains invalid or duplicate entries. Repair or restore the private `providers.json` first.

### ChatGPT - Free tool recovery

The legacy ChatGPT - Free adapter receives a text transcript. The SDK places the current tool catalog beside the latest user request. After a long result the model also gets a compact index of the available names and arguments. A shell failure leaves the file tools registered. An unsupported claim that the local tools disappeared can trigger one corrective response within the normal turn budget. Permission denials take precedence.

The adapter accepts a complete JSON tool envelope or that same object inside one plain `<escape>…</escape>` pair. Streaming and non-streaming responses use the same validator. Malformed, unknown, partial and mixed mutation requests cannot authorize execution. Each action is checked against the active schemas and the host access policy.

For long-running servers, use the [managed terminal](COMMANDS.md#working-on-a-task). See the [local HTTPS trial](../../tests/chatgpt_pty.py), which simulates provider decisions, creates a real local server, reads its output and verifies both HTTP routes and shutdown.


The contract follows the local server's `server/src/routes.rs`. ExoFlow reads `data[].id`, `owned_by` and `supports_tools`. It selects the advertised `00-auto-fusion` alias for automatic routing and suppresses the redundant legacy alias. The server orders eligible backends and handles fallback. Discovery alone does not verify inference or a native effort control.

### ExoLlmAI tools and response recovery

Models advertising native functions receive the allowed schemas through the Chat API. For text-only ExoLlmAI models, the SDK sends the allowed schemas in the instructions and accepts a standalone JSON tool envelope. The adapter checks the entire request before dispatch and uses the normal permission policy. The SDK projects past tool calls and observed results to text for these models. Stored sessions retain structured calls and results.

If a completed ExoLlmAI stream has no visible text or tool calls, the SDK can retry that generation once with streaming disabled. Thinking activity alone does not count as a final answer. The retry keeps the same history. It cannot run an already completed tool again. A partial answer, malformed arguments, an interrupted connection or a cancellation does not trigger this retry.

### Context windows

Open `/context` to see the current window and choose Auto to let the history budget follow the model. ExoFlow reads positive context limits from the catalog. If the selected ExoLlmAI profile has none, it can look up `/v1/models/{model_id}` in the background on selection or restoration. It accepts a matching model ID and platform and stores the result on the active profile. The lookup has a three-second timeout and sends no chat prompt. Fusion does not inherit the window of an arbitrary backend.

- The ExoLlmAI target is 256,000 tokens. A smaller declared limit or a lower local setting takes precedence. A larger window leaves room for tools, conversation, output and safety headroom. ExoFlow requests up to 4,096 output tokens for ExoLlmAI.
- Legacy Exocore free catalogs can declare `contextWindow` on each model under `chatEndpoints`. The target is at most 128,000 tokens. DeepSeek also keeps its separate 20,000-character request constraint.
- A model without a declared or configured window uses 16,384 tokens. A window is separate from provider quota. Token costs are estimates until the provider returns usage.

## Reasoning preferences


**Thinking on** in the footer indicates the saved setting. The main agent asks the model to plan complex tasks, verify results and briefly explain decisions in its answer. This changes the prompt. It cannot enable or disable a server's internal reasoning.

**Thinking** above the input indicates a provider activity event. The SDK recognizes `reasoning` and `reasoning_content` in supported responses and emits a marker with no reasoning text. These fields stay out of the answer, tool calls and saved conversation. A provider that sends only the final answer may never show a live Thinking indicator. An activity event alone cannot complete a turn.


The SDK checks the selected level against the installed capability list on every request. See [OpenAI reasoning](https://developers.openai.com/api/docs/guides/reasoning/) and [Anthropic effort](https://platform.claude.com/docs/en/build-with-claude/effort) for supported wire options. The Exocore chat-compatible adapter requires an explicit declaration before sending reasoning_effort.

## Worker eligibility and rate limits


The SDK records a cooldown for the responding origin after an HTTP 429. Numeric Retry-After values are bounded between one second and one day. The fallback is ten seconds. Ctrl+C cancels a waiting turn. Normal sequential chat requests have no unconditional inter-request delay. Worker requests also use the worker scheduler.

## Exocore tool names

The SDK advertises the same built-in names to Chat Completions, Responses, Anthropic Messages and Exocore. Each turn includes only the tools allowed for that request.

Purpose | Public names
---|---
Read and find workspace files | `tree-exocore`, `glob-exocore`, `grep-exocore`, `read-exocore`
Change workspace files | `create-exocore`, `write-exocore`, `edit-exocore`
Run commands and manage memory | `shell-exocore`, `memory-exocore`
Manage background jobs in the main agent | `cshell-exocore` with `start`, `list`, `output` or `stop`
Look up public information | `fetch_site-exocore`, `search-exocore`, `wikipedia-exocore`
Ask the user | `ask_question-exocore`
Coordinate work when enabled | `subagents-exocore`, `goal_progress-exocore`

An old `tree` call and a `tree-exocore` call both resolve to the same implementation, access policy and repetition counter. New requests and tool history use the public names. MCP tools keep their server-specific aliases. The terminal also labels its own direct folder scan `read_folder-exocore`. Only a user instruction can initiate this scan.

### DeepSeek - Free message size


ExoFlow measures the decoded message before sending. It counts UTF-16 units conservatively, so an emoji may count as two. It limits automatic excerpts, avoids duplicate tool descriptions and switches to compact tool signatures when needed. The active instructions and current question stay intact. When a queued message follows tool results, the request reserves space for both the original objective and subsequent instructions before choosing tool previews. The SDK keeps recent exchanges together and can show the start and end of a long result. For a follow-up after a large tool run, it can keep the prior question and final answer without the intermediate tool traffic.

The terminal reports when the SDK shortens context. The projection is temporary. The session and local artifacts remain available, and a new chat is unnecessary. Ask for a specific file or line range if the next answer needs an omitted detail.

If the service still reports the 20,000-character validation error for a request above 18,000 units, ExoFlow reserves extra space and tries once with a smaller message. If the current instructions, prompt and required tool metadata cannot fit, split the prompt or reduce attached context and active plugins.

### Automatic compaction on DeepSeek - Free

Auto-compaction is on by default. You can keep chatting without typing a command. The terminal checks completed turns before a new request and immediately after the answer. It waits for the current tool exchange to finish. The dashboard and `/context` use the higher of two estimates, the share of the configured history token budget and the share of a 12,000-character history target. The remaining space in the 20,000-character field is for instructions, tool signatures and other request data. The SDK still measures the final message separately.

At 85%, ExoFlow shortens long tool logs locally when that is enough. It keeps the question, answer, call IDs, status and log excerpts together. If the history still needs a summary, ExoFlow sends text without tools in up to eight fragments of 12,000 UTF-16 units each. Each request carries the preceding structured summary and may use provider quota. A malformed response, cancellation, oversized transcript or failed checkpoint write leaves the original history intact.

The terminal shows the estimated token change and `/restore <id>` after a successful compaction. The full conversation before compaction is saved in `checkpoints/`. Restoring creates a separate chat. Use `/compact` to request compaction early once a turn finishes.

For a Linux regression with a disposable profile and a loopback HTTPS server, run `python3 tests/deepseek_pty.py target/release/exoflow`. This requires Python 3 and OpenSSL. Only the child process uses the temporary test CA. No provider account is used.

### Text-only provider replies

The private free-model JSON adapter accepts a complete tool envelope and validates the whole batch before dispatch. It rejects an unknown tool or invalid arguments without running a valid prefix. A clear announcement followed by a separate JSON action can trigger inspection with `tree-exocore`, `read-exocore`, `glob-exocore` or `grep-exocore`. A mixed reply involving a write, shell or other action requires a corrected standalone call. Quoted examples and documented code samples remain ordinary text.

The SDK withholds possible tool payloads across stream fragments. A model that copies the old transcript format can request a validated inspection, but its claimed tool results are discarded. Only a real tool response can supply the result that goes back to the agent. See the [terminal capture](tool-tree.png).

## Continuing after an announced action

The main agent and workers can request a corrected reply when a tool-capable model only announces an action, produces an empty reply or omits a usable tool call. The SDK recognizes common short English and Filipino preambles and explicit requests to inspect local content. This is a heuristic. In the general agent loop the model chooses the tool and supplies its arguments. Each call passes through the normal validation and permission checks.

The recovery policy allows one correction at a stall and at most three corrections across the turn, with intervening tool calls. If the main agent stalls again after an explicit inspection returned tool results, it can spend one remaining step on a text-only report. Tool execution is disabled for that request. An unresolved stall is reported as unverified unless there is a local folder result to report separately. Questions and specific blockers stop the retry. A denied operation blocks further tool execution for that turn. A normal answer ends the turn. The main loop is capped at 24 steps. Each worker has at most eight turns and 12 tool calls and must produce successful tool evidence for assignments requiring action. A failed worker frees its slot without cancelling the remaining workers.

For the private models, use the arrows in `/effort` to preview a behavior profile. Enter saves, `s` applies to this session, and `d` selects the default for review. The profiles adjust instructions. They do not declare model-native reasoning capabilities.

## Direct folder inspection

In Agent mode, `hi read whole project`, `please read the entire repository`, `can you read all` and `paki read lahat` start in the current project. The shortcut does not infer your home directory or a volume root. To choose a particular folder, a direct instruction such as `paki read lahat #src/` or `"/path/to/a folder" can you read all` starts an SDK read before inference. It accepts a single explicit directory, including an absolute path, a workspace mention or a path starting with `./`. General questions, negations, multi-step requests, goals and worker assignments retain the model-driven path.

The app asks before reading a separate eligible absolute directory unless you enabled `/access full`. Denying this request stops before inference. Approval applies only to the main agent for this turn. The folder tool reports its local inventory separately from the model's analysis. Text excerpts can reach the selected provider. Treat even read-only grants as permission to share data.

The scan skips hidden, protected, ignored, binary and non-regular entries. It also skips hard-linked files on Unix. It limits traversal to 4,096 entries, 16 nested directory levels, 128 text files, 256 KiB per file, 2 MiB of read budget and a default timeout of 15 seconds. The count of skipped entries can include directories. The app labels a scan that reaches a safety limit. Excerpts share a separate budget capped at 16 KiB by default. With an advertised ExoLlmAI window the byte allowance may grow to the available history token count, up to 256 KiB. If the complete local read fits, ExoFlow requests a summary with no further tools. For partial evidence it offers only the four read and search tools. If the model only announces another action or returns a malformed call, the next request asks for a text-only report from the evidence. If that fails to provide an analysis, the local scan counts remain available. The count covers local reads. The provider may see only part of each file. A short greeting that abandons an inspection triggers a correction. After an unanswered current-workspace read or a greeting reset, a bare `all` or `lahat` can repeat that request. The shortcut never inherits external folder grants.

To exercise the early read and approval flow offline, set `EXOFLOW_TEST_READ_FOLDER` to an absolute test folder outside the checkout and run `cargo test --locked offline_directory_regression -- --ignored --nocapture`. This opt-in test runs both explicit and current-folder prompts. It approves the specified directory, uses an in-process provider that only announces work and prints aggregate counts. The normal test suite uses disposable files and checks both approval and refusal.

## Reproducing the project checks

Run `cargo test --locked build_a_project_repair_wrong_output_and_respect_denial` to exercise a Rust CLI project, including the failed calculation, correction, rebuild and refusal path. This uses scripted provider decisions and the real Rust compiler.

On Linux, build with `cargo build --release --locked` and run `python3 tests/tool_pty.py target/release/exoflow` with ripgrep available on PATH. The test starts a loopback SSE fixture on an ephemeral port and uses a disposable home and project. It checks two protocols at different terminal widths, the outgoing tool list, six real SDK operations, the final file, history and the text sent to the terminal. It does not need an API account.


Run `python3 tests/exollmai_pty.py target/release/exoflow` to exercise both ExoLlmAI tool paths and a 262,144-token model capped at 256,000. It serves scripted responses on loopback and checks real workspace reads and saved sessions.

Two opt-in checks require a connected local ExoLlmAI service. Set `EXOFLOW_TEST_EXOLLMAI_MODEL` to a saved local profile ID beginning with `custom/exollmai-`. The service may forward these synthetic prompts upstream and consume quota. The tests use disposable files.

- `cargo test --locked -p exoflow-sdk --test exollmai -- --ignored --nocapture` verifies that the model requests a file read and returns a fresh label from that file.
- `cargo test --locked -p exoflow live_exollmai_workspace_after_greeting -- --ignored` supplies a greeting in history and asks the model to report on a two-file Rust project.
