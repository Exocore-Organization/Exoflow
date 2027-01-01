# Notebook and chat controls

Build 4009 keeps tool execution in the authenticated TUI. The app renders replies and manages its own Notebook. No new slash command is required.

## Study in chat

Ask for study material, for example “Pwede pagawa ng notes tungkol sa Express routing at middleware?” The host recognizes common English and Filipino requests, asks for an interactive answer and limits that turn to read-only tools. Mention an explicit workspace file or destination when you want a project file instead. Detection is heuristic. Check the requested path and action before approving any write.

The app renders [supported interactive cards](../interactive/README.md) inside replies and saved Markdown. Models can also reply with ordinary text. Lists of 3–64 consecutive items can be checked off, hidden, reopened and reset locally. A prose block with 2–32 second- or third-level Markdown headings has expandable sections. These controls appear when streaming ends. They do not change the source text, run model tools or mark agent work complete. Review marks are temporary.

Choose **Save note** to store the reply or **Not now** to dismiss the offer. Other assistant messages have a save icon beside Copy. Open the saved reply immediately or go to **Menu → Notebook** to search, read, edit Markdown or confirm deletion. A saved card retains its content, not the state of its controls. A form can prepare a draft for review. Only the owner can send it.

Notebook stores local Markdown in the notebooks folder beside memory, normally `~/exocore/exoflow/notebooks` on Linux. Android uses the app-private guest home. Notes are separate from the model's memory and are not automatically attached to future requests. Keep credentials out of notes. Editing checks the version originally opened and rejects stale writes. The browser lists at most 1,024 files.

## Control the agent

- **+ → Tool permissions → Full access** opens a separate warning. Cancel leaves permissions unchanged. Allow full access applies only to the current runtime. Plan mode retains its restrictions.
- When a tool needs approval, the bottom of the chat shows its action and target. Choose **Review details** to inspect the bounded preview. Deny if a truncated preview is unclear. Esc denies the current request. Approval is tied to its request ID.
- The SDK now treats an introductory question above a group of questions as context. Invalid groups return a validation explanation to the model. An answer never grants a tool permission.
- In **Workspace**, use the trash button on a visible regular file and confirm **Move to trash**. The latest move can be undone in the same runtime and workspace. The host checks the session, file identity, access mode and active work. It refuses a conflicting restore. Older files stay in the private trash directory. Directory deletion and moves across filesystems are unsupported.
- Fireworks repeat on the focused New Year welcome screen. Reduced motion keeps the scene still.

## Linux GUI checks

The test uses a temporary home, a local HTTPS provider fixture, the packaged app and a real TUI. It needs Xvfb, xdotool, Mesa, OpenSSL, FFmpeg and a free loopback port 3210. Keep the two executables together.

```sh
python3 -B exoflow-app/tests/native_gui.py target/release/exoflow-app /tmp/exoflow-study --default-ui --notebook
python3 -B exoflow-app/tests/native_gui.py target/release/exoflow-app /tmp/exoflow-tour --default-ui --ui-tour
```

## Rendered evidence

The packaged Linux app ran under Xvfb. The phone-sized captures show the desktop build resized to 360 or 390 pixels.

| What to check | Captures |
| --- | --- |
| Tagalog Express lesson from DeepSeek V4.1 Flash Free | [Desktop](study-desktop.webp) · [Narrow](study-phone.webp) · [Practice quiz](practice.webp) |
| Plain Markdown and a card-based study reply | [Narrow outline](markdown.webp) · [Save offer](notebook-offer.webp) · [Reopened note](notebook-reader.webp) |
| Runtime controls | [Effort](effort.webp) · [Dangerous mode](danger.webp) · [Command approval](permission.webp) |

The Express lesson used a synthetic Tagalog prompt with the native card instructions on the configured live provider. A local HTTPS fixture replayed the resulting text through the app and TUI. The response included JavaScript fences inside a JSON string. The title reader now parses a JSON value instead of stopping at embedded backticks. Code inside a notes section supports highlighting and copying. Embedded examples cannot recursively create cards.

The workspace test [confirmed removal](trash-confirm.webp), checked that the file disappeared and [clicked Undo](trash-undo.webp). The [restored file](restored-file.webp) contained the original random test string. This happened with no additional provider request.

For the fireworks check, two screenshots taken after four seconds showed different pixels inside a 104 × 150 region left of the mascot. Compare [frame A](loop-a.webp) and [frame B](loop-b.webp). Software rendering under Xvfb is unsuitable for estimating phone battery life.
