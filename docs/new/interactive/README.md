# Native interactive replies

Ask in normal chat. For example, “Teach me how a parabola changes. Give me sliders, a short quiz and a violet palette.” For a project, try “Read the workspace, then show its main modules as a clickable blue map. Include only relationships you verified.” No extra command or plugin is required. Ordinary replies can still be plain Markdown.

The app connects to the updated TUI host. Restart both processes after finishing any active work. The host describes the available controls in the app's model request. The model decides whether to use them, so results can vary by provider. The standalone terminal keeps its usual instructions. It can show the source of a saved interactive reply as text.

## What you can do

- Switch tabs, inspect list rows, copy individual details, and expand some or all note sections.
- Compare values with tables, statistics and bars. Tap, drag or use the arrows to inspect a point on a line graph. Select a diagram node for its details. Wide maps pan within the card.
- Adjust a quadratic's coefficients, inspect points, zoom and reset. Adjust the legs of a right triangle and see the hypotenuse change. A bounded math renderer handles common fractions, roots, scripts, matrices, cancellation and annotations. Unsupported notation stays readable as source.
- Flip a study card, request hints, answer questions, review local scores or retry. A quiz uses the answer key supplied by the model. A form can put completed responses into an empty draft for review. Sending still requires the normal send action. Existing drafts and attachments stay intact.

Interactive state is local to the running view. The saved conversation keeps the model's original reply. Reopening the app rebuilds its controls with initial values. Keep sensitive data out of form fields, just as you would in chat.

## Compaction

A successful automatic or manual compaction produces its own report. The TUI supplies estimated history tokens before and after the operation, using serialized bytes divided by four and rounded up. The bar shows the remaining fraction. The percentage describes the change in history, independent of account quota and billing. A zero baseline has no percentage.

The notes come from the validated checkpoint. Empty sections are omitted. When only local tool logs were shortened, the report describes that operation. Session metadata retains the latest report, with summary text reused from the checkpoint in history. Failed compaction never produces a success card. The existing TUI restore command remains available.

## Data format and boundaries

The model can combine blocks and tabs in a fenced `exoflow` JSON object. See the [model instructions](../../../exoflow-tui/src/terminal/native_cards.txt) and [native parser](../../../exoflow-app/src/native/view/cards.rs) for supported fields. This is an example of the data format.

```exoflow
{"title":"Parabolas","color":"#A591FF","tabs":[{"title":"Explore","blocks":[{"type":"quadratic","a":1,"b":0,"c":-2}]},{"title":"Practice","blocks":[{"type":"quiz","questions":[{"question":"Which coefficient changes the vertical offset?","choices":["a","b","c"],"answer":2,"explanation":"Set x to zero. The remaining term is c."}]}]}]}
```

Each card accepts up to 32 KiB of JSON, six tabs and 24 blocks. The parser checks dimensions, graph edges, choices, answer indices and numeric ranges. The app keeps up to 20 parsed cards in a cache. Partial card data stays behind a progress label while the answer streams. Invalid cards fall back to copyable source. Colors use six hexadecimal digits and are adjusted for legibility on the current surface.

A generated interface is a local explanation or concept. Its controls have no generic action handler, code evaluator, network client or filesystem access. For example, a proposed extension manager can show details, while a real installation still requires the existing plugin workflow.

## Appearance

Original uses neutral surfaces and monochrome controls. On January 1, the welcome screen greets the user for the local year. Select **Settings → Appearance → 2027** to keep the 2027 greeting, midnight or champagne surfaces, fireworks, horns and confetti. Tap the fox to replay the short entrance. Reduced motion leaves a static illustration. Decorations stay on the welcome screen.

## Provider and renderer checks

A synthetic request to DeepSeek V4.1 Flash Free used the app's card instructions and asked for a compact purple Pythagorean theorem lesson with adjustable legs and a multiple-choice question. The model returned a two-tab card containing prose, a formula, a right triangle and a quiz. The local HTTPS test replayed that card through the packaged TUI to capture the native app. This checks one model response. The other model selections were tested with a loopback fixture.

| Explore | Adjust the height | Quick check |
| --- | --- | --- |
| ![Model-generated triangle](triangle.webp) | ![Changed leg and hypotenuse](triangle-slider.webp) | ![Model-generated question](triangle-quiz.webp) |

[Desktop view](triangle-wide.webp)

The separate file-review test uses a disposable workspace and scripted HTTPS responses. The tool really reads a fresh file. The app reconnects to the existing TUI after restart. The summary prose is scripted and the before and after counts come from the host. Run the tour in an isolated Linux desktop test environment with Xvfb, Mesa, FFmpeg, OpenSSL, xdotool and a free loopback port 3210.

```sh
scripts/build-linux.sh both
python3 -B exoflow-app/tests/native_gui.py target/release/exoflow-app /tmp/exoflow-captures --default-ui --ui-tour
```

| Original on January 1 | 2027 | Context report |
| --- | --- | --- |
| ![Neutral home](390.webp) | ![New Year](2027.webp) | ![Expanded notes](compact-expanded.webp) |

[Desktop](2027-wide.webp) · [Landscape](2027-landscape.webp) · [Compaction](compact.webp)

| Review | Answer | Score |
| --- | --- | --- |
| ![Notes](read.webp) | ![Answer feedback](answered.webp) | ![Quiz result](score.webp) |

[Unanswered quiz](quiz.webp) · [Concept map](map.webp) · [Selected node](node.webp) · [Graph](plot.webp) · [After dragging](plot-adjusted.webp)

All images here are Linux window captures. Narrow windows exercise the same Rust view at phone widths. They do not verify Android touch, keyboard, notifications or installation.

## Local measurements

The Linux x86-64 DEB tour mapped the window in 444 ms and detected the TUI in 462 ms. The separate reattach run mapped the window in 186 ms. Measurements are from a single Xvfb software-rendered run with builds in progress. Other runs varied with machine load.

| Process | Idle RSS | Peak sampled RSS during interaction | CPU over 3 seconds idle |
| --- | ---: | ---: | ---: |
| Native app | 123,136 KiB | 146,912 KiB | 1.33% of one core |
| TUI host | 9,852 KiB | 14,700 KiB | 0.00% of one core |

The restored-session test compacted an estimated 407 history tokens to 103, a reduction of 74.69%. The reported savings depend on the conversation. The tour also verified that quiz, diagram and graph interactions made no additional provider requests. The 1,694 ms from submission to the saved file review includes an intentional pause for the activity capture.
