# ExoFlow native app · build 4011

These captures show the packaged Linux app at 390 logical pixels under Xvfb with temporary data. The thinking recording uses a delayed local provider response. Android notification and touchscreen behavior still need physical testing.

[Opening animation](startup.webp) · [Thinking animation](thinking-motion.webp) · [Engine controls](engine-active.webp) · [Updates](about.webp)

| Settings | Theme | Permissions |
| --- | --- | --- |
| ![Grouped searchable settings](settings.webp) | ![Mist and Glass selected](theme-selected.webp) | ![Permission choices](access.webp) |

| Pet size | Drawing | In chat |
| --- | --- | --- |
| ![Mochi at 190 percent](pet-size.webp) | ![Local pixel editor](studio.webp) | ![Kitsu above the activity bar](thinking.webp) |

## Personalize the app

- Open Settings from the sidebar or press Ctrl+, on desktop. Search by setting name. The profile opens chat history and the local engine row shows connection status.
- Under Theme, choose Light, Dark or System. Try a preset color or pick a custom color. Round, Square and Glass change settings icons. Original and 2027 are app styles. Code syntax stays separate.
- Tool permissions uses the connected host's access policy. Check the warning before choosing Full access. Closing the window leaves the same permissions in effect if the host keeps running.
- Under [Pets](pets.webp), choose Kitsu, Mochi, Pip, a [saved drawing](custom.webp) or None. Draw pet stores one 16 × 16 pixel design locally. Saving replaces the custom slot. It does not load third-party packages. Custom chat size runs from 50% to 250% and scales down to fit short windows. Drag the pet sideways during a task. Quiet mode hides reactions.

## Keep the local engine available

On Android, allow notifications, finish Ubuntu setup and start the local engine. The private Android foreground service owns the Ubuntu process and runs the existing authenticated TUI listener on 127.0.0.1. Closing the chat window leaves that service running. Tap the notification to return. **Stop engine** cancels the session and turns off automatic startup. A stopped process cannot continue a task.

The service attempts to recover an unexpectedly interrupted guest after 1, 2, 4 and 8 seconds. Two minutes of stable operation reset the retry count. Android sticky service recovery is limited to three restarts per two minutes and requires an authorized session. The supervisor checks for an existing authenticated listener before spawning another one. It never resubmits the last prompt. [Android can stop the entire app](https://developer.android.com/develop/background-work/services/fgs/handle-user-stopping). Force stop and system resource limits can interrupt availability.

On desktop, open **Settings → Local engine → Keep engine running on close**. This option is off by default. **Start when ExoFlow opens** is a separate preference. The app can reconnect to a running host without starting a second one.

## Verification

The Linux GUI tour used a real TUI with isolated storage and scripted provider responses. It exercised model switching, workspace reads, tool history, interactive cards, Notebook, denied actions and restoration. The settings run changed color and icons, resized Mochi, drew and saved a pet, closed the window and verified the same host PID on reopening. Explicit Stop terminated that host. To repeat the settings run with the app and TUI installed together, use an isolated test account with Xvfb, xdotool and the capture tools from the GUI harness.

```sh
python3 exoflow-app/tests/native_gui.py "$PWD/target/release/exoflow-app" /tmp/exoflow-settings --default-ui --settings
```

For a connected Android device running the debug APK, use the following read-only checks. Run the first command while connected and again after dismissing the task from Recents. Compare engine PIDs, reopen via the notification and check that a second file read succeeds. Verify that the previous request was not repeated. Tap Stop engine and run the last command.

```sh
exoflow-app/scripts/check-device.sh running
exoflow-app/scripts/check-device.sh stopped
```

The PID check covers service continuity. A successful authenticated request also checks the guest. Repeat with screen lock and unlock. Check notification denial and explicit force stop separately. No device was attached for this build.

## Updates

Open **Settings → About ExoFlow**. Checks are manual by default. The optional daily check runs while the app is open. See [official updates](../UPDATES.md) for trusted builds, matching deltas and full package fallback. These local test packages lack a pinned production verification key. Anonymous release discovery cannot read private releases. No live update or platform installer was exercised.
