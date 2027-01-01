# Chess and chat shortcuts

Open the app drawer and choose **Chess**. In chat search, **Notebook**, **Skills & plugins** and **Chess** stay above the chat list. On small screens the middle button reads **Plugins**. You can also choose **Play offline chess** on the disconnected runtime screen.

| Choose a shortcut | Start playing | Change the board |
| --- | --- | --- |
| ![Search shortcuts](shortcuts.webp) | ![Kitsu and the Meadow board](chess.webp) | ![Palette editor](board-design.webp) |

## Play

The first game starts with White against your equipped pet at Casual difficulty. Tap a piece to [show legal destinations](targets.webp), then tap a target. You can also drag a piece. The paw opens the app's pet picker. Use Back to return with your [new companion](mochi.webp). The choice applies to chat too.

**New** opens the [game setup](new-game.webp). Choose White, Black or Random and a mode.

- **Offline** uses the app's Rust chess engine. The five search levels range from Beginner to Expert. The pet represents this opponent. A connected TUI and a model account are optional for offline games.
- **Two players** lets two people take turns on one device. Use the arrows at the top to flip the board.
- **AI model** uses the [connected TUI's model list](model-choice.webp). The TUI gives the provider the position in FEN and a list of legal moves, with a chess instruction. The request excludes chat, files and agent tools. Provider usage may be billed. The app only plays a single legal reply. A timeout, disconnection or unusable move pauses the opponent. Choose **Resume** or **Play offline**. Restart an older local engine with the matching TUI if this option is unavailable.

The engine supports castling, en passant, promotion, checkmate and stalemate. For casual play it automatically ends games for threefold repetition, the fifty-move rule and recognized insufficient material. **Undo** takes back one move in two-player mode or a completed pair against an opponent. **Resign** asks for confirmation.

## Personalize and resume

**Board** includes Meadow, Lagoon, Walnut, Orchid and Slate. Set the light and dark squares and move highlight independently, with an optional coordinate overlay. The speaker button mutes or enables short synthesized wood impacts. Captures have a second impact. The game works without an audio device.

The app saves the current position after moves and board changes. **Save** makes a separate dated snapshot. **History** shows the move list and [saved boards](history.webp). Select a timestamp to resume. Starting a new game or restoring another snapshot also saves the game you are leaving if it has moves.

The app writes versioned JSON under the local runtime profile's `chess/` directory. The active board is `current.json`. Each save uses a temporary file and replacement. Loading replays the move list and rejects illegal moves. Saves are local to this app profile. Restoring a game while the model is due to play requires an explicit resume.

## Verification

These are Linux app captures at 390 × 844 with a disposable profile. Run the desktop test with matching app and TUI binaries in the same directory and an isolated free loopback port 3210.

```sh
python3 -B exoflow-app/tests/native_gui.py target/release/exoflow-app /tmp/exoflow-chess --default-ui --chess
```

The test plays against the local engine, saves, undoes, restores, changes the pet and palette, then exercises a model turn using a scripted loopback provider. It checks the request count and [reopens the resulting board](resumed.webp) after an app restart. The model name in the capture identifies the selection. This test does not contact that online provider.

Physical Android input and speaker playback, Windows execution and live provider quality still need verification.
