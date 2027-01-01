# Conversation and tool history

Consecutive calls from the same worker share a single row. The row shows the number of actions, the current action while work is running and any failures. An assistant message or change of worker starts another group. A tool that finishes late still updates its original row.

![Three file reads collapsed between two assistant messages](conversation-after.png)

## Send a follow-up

While the agent is working, type the extra instruction and press **Enter**. The line above the composer shows how many messages are waiting and previews the first one. For example, while the agent checks a route you can add “Also verify the empty cart.”

The next safe request includes the oldest follow-up after the complete batch of tool results. The agent receives a separate user message and keeps the original objective unless you change it. A reply that ends without another tool call finishes first. Scoped operations such as plugin mentions, attached folders, a goal or a pending mode switch also get a fresh turn. A queued message cannot grant permission.

Open **/queue** or press **Ctrl+Q**. **Send next** moves a message to the front. **Replace** edits it in place, with Esc to keep the original. **Edit** moves it to the composer. **Delete** removes one message. At 32 messages the composer keeps the new draft. Cancelling a running request pauses the queue. Use **Send now** to restart it. Pending messages live in memory until delivery. Delivered messages become ordinary saved prompts.

![Two queued follow-ups with an editable draft at 53 columns](queue.png)

## Inspect a result

Click anywhere on a summary to see its calls in start order. Click any call to see its command, path and available output. Several results can stay open at the same time. Closing a group remembers which results were open. Inspection never sends a request or executes a command.

| Key in tool history | Action |
| --- | --- |
| F6 | Focus the latest visible group, or leave navigation |
| Ctrl+O | Toggle the focused item, or focus and toggle a group |
| Tab or Down | Next visible item in the list |
| Shift+Tab or Up | Previous item |
| Right | Expand |
| Left | Collapse, or move from a closed child to its group |
| Enter | Toggle the focused row |
| Esc | Return to the draft |
| PageUp and PageDown | Scroll the conversation |
| End | Return to the latest message |

Outside navigation, Tab still completes suggestions and Shift+Tab still switches modes. End edits a nonempty draft. Ctrl+O also works on a subsequent standalone code or error card. Use the wheel to scroll, drag to select text, or enter `/copy` for the terminal's native selection. Tap support depends on the terminal forwarding mouse events.

![An open shell command with a wrapped pipeline](conversation-80.png)

## Source previews

Expand a creation or read to see numbered source. The file extension determines the language. The current transcript palette colors tags, attributes, values and identifiers. Long lines wrap beneath the source, keeping the line number separate. Edits and overwrites retain their addition and deletion colors. Use `ui.tools.syntax_highlighting` in settings to turn highlighting off.

![Created HTML with the Exocore theme](syntax-exocore-80.png)

[32-column view](syntax-exocore-32.png) · [Light theme](syntax-github-light-80.png)

## Responsive tables

Ask for a comparison, a breakdown of the files in a project or a table of skills. ExoFlow recognizes standard Markdown pipe tables and the plain `│` format with a horizontal rule. Each column wraps independently. File counts align on the right and long paths can break at directory or word boundaries. Short blocks of three or more metadata fields also line up with hanging values.

For a titled table, use these lines in the assistant response.

```text
<box-table-exocore title="Project structure">
Subsystem | Files | Description
:--- | ---: | :---
anim/ | 22 files | Animation engine and motion planning
app/ | 5 files | Main app and debug mode
</box-table-exocore>
```

Keep each row on one source line. Escape literal pipes with `\|` or enclose the text in backticks. Fenced examples stay as code. The wrapper is optional. The application treats it as presentation markup and ignores enclosed legacy actions. A comparison with too many columns for the current width switches to stacked records. Widths below 12 content cells and unsupported layouts fall back to ordinary text. Resizing and changing themes reuse the original message. Saved contents and model history stay unchanged.

[80 columns](table-80.png) · [40 columns](table-40.png)

## Preferences

Use `/settings tools.mouse_interaction off` to disable terminal mouse capture. Use `/settings tools.mouse_interaction on` to restore it. Every setting below accepts on or off. Omitting the value toggles the setting. Preferences live under `ui.tools` and `ui.conversation` in the existing settings file.

| Setting | Default | Effect |
| --- | --- | --- |
| `tools.group_consecutive` | on | Combine adjacent calls as they arrive |
| `tools.collapsed_by_default` | on | Start new groups closed |
| `tools.show_duration` | off | Show available timing on call rows |
| `tools.show_raw_tool_names` | off | Use the execution label supplied by the host |
| `tools.show_command_preview` | on | Include a short shell command in the label |
| `tools.syntax_highlighting` | on | Color commands, supported file previews and diffs |
| `tools.remember_expansion` | on | Keep individual results open when reopening their group |
| `tools.mouse_interaction` | on | Enable mouse capture for the terminal UI |
| `tools.compact_errors` | on | Use a short diagnostic in place of a generic failure label |
| `tools.ascii` | off | Use ASCII markers for groups and assistant messages, also automatic on dumb terminals |
| `conversation.compact_mode` | on | Keep tool summaries next to the preceding paragraph |
| `conversation.minimal_indentation` | on | Use a smaller left margin for tools |
| `conversation.smooth_streaming` | on | Show incoming assistant text before the final message arrives |

## Storage and rendering

- Each local invocation has a unique identifier shared by start, output chunks and completion. Independent workers can use the same tool concurrently. The terminal matches restored results by the provider's saved call ID.
- When a model requests a tool, the assistant’s visible introduction stays above the result. The terminal replaces a streaming preview and its selection in one update. If a connection fails, the visible prefix stays above the error. Partial replies and discarded retry announcements stay in the open view only. Completed answers and introductions attached to valid tool calls use saved history.
- The viewport maps rendered rows to items after wrapping and scrolling. Dragging or releasing over a different item cancels the click. The keyboard uses the same items, including rows currently outside the viewport.
- The active layout keeps one row per closed group. It only prepares detail spans for opened calls and reuses unchanged rows until content, width, syntax settings or theme change. Only visible headings need styling on a spinner tick.
- Expansion belongs to the current view. Reopening a saved session rebuilds groups from the messages in that session using the configured defaults. A compacted conversation can contain a summary in place of older calls. Use the earlier checkpoint to inspect the original exchanges.
- The SDK's existing output limits still apply. Large results can include a saved artifact path. Full result text already supplied to the terminal stays in memory for the active transcript. Opening many long outputs increases layout memory. Redaction covers common credentials and control sequences, but avoid putting secrets in commands.

## Terminal captures

The [before](conversation-before.png) and [after](conversation-after.png) captures use the same three-read scenario at 80 × 32. The expanded views use a scripted transcript in Ratatui's test backend. The [directory listing](tool-tree.png) uses a real SDK call in a disposable project.

[32 columns](conversation-32.png) · [40 columns](conversation-40.png) · [60 columns](conversation-60.png) · [80 columns](conversation-80.png) · [100 columns](conversation-100.png) · [120 columns](conversation-120.png)

Linux pseudo-terminal tests exercise real SGR press and release events, resizing, keyboard focus, suspend and resume, terminal cleanup and a saved session. The streaming test uses a local server, performs real SDK actions and opens a file result through the keyboard. Windows and physical Android touch behavior remain unverified.

## Release benchmark

The same 100 × 32 Ratatui test backend received a start and a completion for each read, with 512 bytes of result text per call. Each run timed event handling, the first draw and 101 subsequent draws. Each column below reports the median of three alternating Linux release runs for the previous renderer at `e7b12e6` and the grouped renderer. Times are milliseconds.

| Calls | Renderer | Event handling | First draw | Median redraw | p95 redraw | Transcript rows |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 1,000 | Previous | 2.838 | 12.691 | 2.087 | 2.696 | 2,800 |
| 1,000 | Grouped | 3.969 | 0.648 | 0.445 | 0.480 | 1 |
| 10,000 | Previous | 38.031 | 10.741 | 2.151 | 2.731 | 2,800 |
| 10,000 | Grouped | 39.675 | 0.638 | 0.420 | 0.452 | 1 |

The previous transcript retained the last 400 cards. The grouped transcript retained every call and took 1.644 ms longer to process the 10,000-call batch. Its median redraw time fell by about 80%. These figures cover the collapsed view and exclude model latency, terminal emulator painting and opening large outputs.

Run the release benchmark from the repository root.

```sh
cargo test --release --locked conversation_benchmark -- --ignored --nocapture
```
