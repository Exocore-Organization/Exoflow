# Mini Games

Choose **Mini Games** in the drawer, in the [chat search shortcuts](shortcuts.webp), or on the offline connection screen. The library opens locally. You can leave a message in the composer while you play.

| Drawer | Library | Saved position |
| --- | --- | --- |
| ![Mini Games below Notebook](drawer.webp) | ![Chess in Mini Games](library.webp) | ![A saved game ready to continue](continue.webp) |

Tap anywhere on the Chess card to play. The board preview shows the current position and selected colors. A game in progress offers **Continue** and shows whose turn it is. A finished game offers **Review**. For a different game of chess or an older snapshot, use **New** or **History** inside [Chess](../native-4014/README.md).

Back or Escape from the board takes you to the library. Back again returns to where you entered. Opening the library does not request a model move.

## Adding another game

Add a variant to `Game` in `exoflow-app/src/native/view/games.rs` and list its title in `GAMES`. Implement the matching preview and play branches. The compiler checks both matches. Keep preview rendering passive and game saves in a dedicated directory inside the client profile. Return to `Page::MiniGames` when the player leaves the game. The same scrollable grid handles additional games without adding more drawer rows.

The captures show a packaged Linux app at 390 × 844 using a disposable test profile.
