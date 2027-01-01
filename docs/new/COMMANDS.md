# ExoFlow commands

Use `/help` to search names, aliases, descriptions and categories. In the composer, Enter on a **partial** command fills the selected name and adds a space. For example, type `/b`, press Enter, type `hi`, then press Enter to submit `/btw hi`. A fully typed name or alias runs on Enter. Tab completes without running. Esc closes a menu and Ctrl+C dismisses the current dialog first.

Command | Aliases | Purpose
---|---|---
`/access` | — | Configure permissions
`/btw` | — | Ask separately without tools or project context
`/chat` | `/stats` | Show chat info and stats
`/checkpoint` | — | Save a conversation checkpoint
`/clear` | `/cls` | Clear conversation
`/compact` | — | Compact completed history with a restore point
`/context` | — | Set context budget
`/convo` | `/session`, `/sessions` | Switch saved session
`/copy` | — | Pause updates for native text selection
`/cshell` | — | Background processes · start COMMAND, stop ID
`/diff` | — | Inspect changes in the current Git workspace
`/doctor` | — | Inspect local runtime and storage
`/effort` | — | Model effort or behavior profile
`/export` | — | Export this conversation as private JSON
`/goal` | — | Objective \| criteria, resume or cancel
`/health` | — | Show performance counters
`/help` | `/?` | Browse commands
`/ide` | — | Find editor or open path:line
`/init` | — | Initialize project context
`/mode` | — | Switch plan or agent mode
`/model` | `/models` | Search or switch models
`/new` | — | Save the current conversation and start a fresh chat
`/pause` | — | Pause before the next agent step
`/plugins` | — | Installed plugins, marketplace, MCP and skills
`/queue` | `/q` | [Review, edit or prioritize follow-ups](CONVERSATION.md#send-a-follow-up)
`/quit` | `/exit` | Exit ExoFlow
`/raw` | — | Redacted plain response
`/remote` | — | Manage [paired access](PAIRING.md), review proposals and revoke devices
`/rename` | — | Rename this conversation
`/reset` | — | Reset ExoFlow local state
`/restore` | — | Restore a checkpoint in a new conversation
`/resume` | — | Resume a paused turn
`/retry` | — | Restore the previous user prompt for review before sending
`/search` | — | Search stored conversation text
`/settings` | — | Configure preferences
`/skills` | `/skill` | Manage project skills
`/status` | — | Conversation, model and runtime
`/subagent` | `/subagents` | Inspect workers or stop ID
`/tasks` | — | Track tasks and dependencies
`/theme` | — | Pick terminal colors
`/thinking` | `/think` | Show thinking activity and request verification for complex tasks
`/update` | — | Check, stage or install [verified updates](UPDATES.md)
`/usage` | — | View token usage and limits
`/verify` | — | Run project checks

## Keyboard and recovery

- Click anywhere on a [tool group or command row](CONVERSATION.md) to open or close it. F6 focuses history. Use Tab or Shift+Tab to move, Enter or Ctrl+O to toggle, Esc to return to the prompt and End to return to the latest message. Disable mouse capture with `/settings tools.mouse_interaction off`.

- Use `/new` to start a blank conversation with the same workspace, model and preferences. Use `/convo` to reopen the previous chat. A new chat gets its own ID, context, tasks and usage. The Up arrow still recalls previous prompts. Finish or cancel pending work before switching. A failed save leaves the original conversation open.
- Type directly in `/models` to filter installed models, or open ExoLlmAI and [search its catalog](model-search.png). Search by name or ID. Enter activates the highlighted result immediately. Ctrl+U clears, Esc clears or goes back. Try `/models search coder` or `/model custom/<name>` for an exact switch.
- Choose ExoLlmAI under `/models` or enter `/models exollmai` for the local server. If authentication is required, use the [masked key prompt](PROVIDERS.md#exollmai-v1). ExoFlow remembers validated URLs and keys across restarts. Use `/models add <name> <protocol> <URL> <model>` for a custom connection and paste the secret in the separate [masked field](custom-login.png). Keep secrets out of commands and chat. If login interrupts queued work, use `/queue` to review pending prompts before resuming.
- With an empty prompt on the home screen, Left and Right switch between Conversation, Subagents and Tasks. While typing, the same keys move the cursor. With terminal mouse reporting, click the visible tabs or the dashboard shortcuts for status, plugins and help. The panel stays above the chat unless the viewport is too small to keep messages readable.
- In `/status` and `/usage`, use Left and Right for tabs, Up and Down to scroll, and `u` for Usage. The recent requests chart uses up to 24 samples from this conversation. The calendar counts saved chats by creation date in UTC for up to 12 weeks. It skips folders with more than 4,096 entries. Missing provider quotas stay unknown.
- In `/plugins`, type to filter, use Left and Right to change tabs, and press Enter for details. Tab toggles an installed item. Use `/plugins mcp` for server management. The standalone `/mcp` command has been removed.
- Open [Thinking](thinking.png) with `/thinking`. Use ↑ or ↓ and Enter to save, or type `/thinking on` or `/thinking off`. Each model keeps its preference across restarts. See [reasoning preferences](PROVIDERS.md#reasoning-preferences) for the difference between a saved profile and a live provider event.
- In `/theme`, the syntax sample appears at the top. Arrows preview themes and Tab changes whether the choice is saved or used for this session. Enter applies and Esc restores the previous theme. In `/effort`, arrows adjust the selection. Enter saves, `s` applies for the session, and `d` previews the default.

- Shift+Tab or `/mode` changes between Plan and Agent. During a response, the switch takes effect for the next turn. Toggle again to undo a pending switch. Plan mode restricts tools. Alt+Left opens tasks and Alt+Right opens workers. Arrow keys switch lists. Mobile users can enter `/tasks` and `/subagent`.
- Use Up at the top of the composer to recall a previous request. Down returns to the draft. `/copy` suspends conflicting mouse capture for native selection. Enter, Esc or Ctrl+C leaves selection mode.
- Type `@exo` to find enabled plugins and skills. Move with Up and Down. Tab or Enter completes the mention, then type your instruction. Esc dismisses suggestions. Completion alone does not contact a service.
- Drop a local file or folder after your request. A recognized bracketed paste adds a separator where needed and quotes paths with spaces. A terminal that sends individual keystrokes can only be corrected on submission for a recognized request verb followed by a verified absolute path.
- Type `#` for folder-first suggestions. Try `#src/` or `#"two words/"`. Use Up and Down to select and Tab to complete a path. Keep typing to browse nested folders. The picker stays inside the workspace.
- To inspect a separate directory, include its absolute path in your message. By default you can approve the first eligible directory for this turn. This allows the main agent to use `tree`, `glob`, `grep` and `read` on absolute paths there. File contents can reach the selected provider. It grants no extra access to workers, edits or shell commands. The workspace stays unchanged. [Direct folder reads](PROVIDERS.md#direct-folder-inspection) start locally for explicit requests such as `can you read #src/`.
- After a successful save the exit summary prints a copyable resume command. Narrow terminals can show the shorter `-c` form or the session picker. Use `/convo` or `exoflow --convo ID` to resume work. The launch directory is the workspace. ExoFlow warns about a different saved directory. `/restore ID` opens a new branch from a checkpoint. [Storage and recovery](STORAGE.md) lists paths.
- `/context auto` budgets for tools and output. [DeepSeek - Free auto-compacts at 85%](PROVIDERS.md#automatic-compaction-on-deepseek---free) without waiting for another message. Use `/compact` for an early pass and `/restore ID` to reopen the original history in a new conversation. `/context low`, `medium` and `high` cap history at 6k, 12k and 18k respectively, subject to model limits.

## Working on a task

- Send additional instructions with Enter during a run. The first waiting message can join the next request after a complete tool batch. Use Ctrl+Q or `/queue` to manage up to 32 pending messages.
- In Agent mode you can ask the main assistant to start a development server, inspect its logs or stop it. Its `cshell-exocore` actions use the same job numbers you see in `/cshell`. The assistant can inspect only its own jobs in this conversation. Start and stop ask for permission except in Full access. List and output are read operations. Plan and Read only hide the tool. ExoFlow retains up to 12 jobs including four active jobs. The model receives up to 8 KiB of recent output per inspection after best-effort redaction. A job number confirms scheduling. Verify the service separately.

- `/goal objective | success criteria` starts a bounded goal. Use `/goal` for progress, `/goal resume` to continue and `/goal cancel` to end it.
- `/tasks add Title` creates a task. Append ` | after 1,2` to require earlier tasks. Use `/tasks start ID`, `block ID`, `pending ID`, `cancel ID` or `done ID`. Mark work done only after verification. `/tasks assign ID WORKER` records an existing worker ID.
- Ask the model for workers in a normal message. `/subagent` opens their activity, `/subagent stop ID` cancels one. `/btw QUESTION` uses a separate conversation without tools. Use `/btw stop` or `/btw clear`.
- `/cshell start COMMAND` asks before launching a managed background process unless Full access is active. Enter inspects its output. Use `/cshell stop ID` to cancel it. Approved processes have your account's operating-system permissions.
- `/access ask` requires approvals beyond workspace inspection. `/access workspace` also allows creating files and targeted edits. Shell, complete rewrites, network, MCP and memory operations still ask. `/access read-only` blocks project changes and process launches. The older `--yes` launch flag selects Workspace.
- Choose **Full access** in `/access` or enter `/access full` for this run. In Agent mode, tools and workers may execute commands with your OS account privileges, change files, access the network and use explicitly mentioned enabled MCP servers without asking. Only enable this in a trusted environment. Plan mode remains read-only. Reset, third-party installs and user questions still require your input. Use `/access ask` to switch back, or exit to restore your previously saved policy.
- See [model connections and effort](PROVIDERS.md) and [plugin discovery and installation](PLUGINS.md). Review the source and permissions of each plugin before enabling it.
