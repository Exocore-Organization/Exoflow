# Notebook and agent controls in build 4010

## Choose how the agent works

Open **Agent effort** from the composer or **+ → Tool permissions** in the app. The check marks the current value. Bars indicate effort and icons distinguish access levels. A soft sweep moves around the selected row while the window is focused. Reduced motion keeps the outline still. The text stays at full contrast. Choosing **Full access** still requires separate confirmation.

[Watch Agent effort](effort-motion.webp) · [Watch Tool permissions](access-motion.webp)

## Read interactive cards

Chat and Notebook use the same card renderer. Fact tiles wrap according to the available width and the length of the values. Rows grow to fit their tallest value. Choose a tab for a topic, expand a numbered section to read its notes, or use **Expand all**. The captures use a reconstructed sample in a temporary library.

[Desktop card](facts-desktop.webp) · [Narrow card](facts-phone.webp)

## Remove one or several notes

1. In **Notebook**, use the trash icon beside a note or choose **Select** for several notes.
2. Search by title before selecting. **Select all** includes only search matches. Changing the search clears the selection.
3. Choose **Delete** and review the titles. Cancel or go back to keep the notes. **Delete permanently** removes the listed notes from this device. There is no undo.

The app checks each entry against its title, file size and modification time before starting the batch and again before removing it. If the initial check fails, refresh and review the selection again. An error during removal can leave a partially completed batch. Check the remaining list before retrying.

[Library](library.webp) · [Filtered selection](selection.webp) · [Confirmation](review.webp)

## Reproduce on Linux

Use the [native test prerequisites](../README.md) and the packaged app and TUI in the same directory. The test creates four disposable notes, cancels a filtered removal, checks the remaining files after confirmation and removes one more note. The app runs under Xvfb. The narrow captures show Linux at a phone-sized viewport.

```sh
python3 -B exoflow-app/tests/native_gui.py target/release/exoflow-app /tmp/exoflow-library --default-ui --library
```
