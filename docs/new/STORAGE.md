# ExoFlow storage

Run `exoflow --storage` to print the active paths. The interactive `/doctor` command shows the data and private settings paths.

Platform | Restorable data | Settings and managed skills
---|---|---
Linux | `~/exocore/exoflow/` | Same directory
Windows | `%LOCALAPPDATA%\Exocore\ExoFlow\` | Same directory
Native Android APK | `getFilesDir()/exocore/exoflow/` | Same app-private directory
Android Termux TUI | `/storage/emulated/0/exocore/exoFlow/` if writable | `~/.local/share/exocore/exoflow/` in private app storage

On Linux the default is `~/exocore/exoflow/`. Explicit EXOFLOW_HOME, EXOFLOW_DATA_DIR and legacy EXOCODE_HOME overrides still support isolated profiles. Use an absolute path for private profile overrides. Android restricts them to paths under the private home. Windows falls back to the user's AppData/Local directory if [LocalAppData](https://learn.microsoft.com/en-us/windows/win32/shell/knownfolderid) is absent.

## Provider connections

The default Linux provider directory is `~/exocore/exFlow/`. Linux treats this as a separate location from `~/exocore/exoflow/`, which still holds sessions, prompt history, memory and settings. With an absolute storage override, ExoFlow uses that private root for both. Windows and Android use the private configuration directory for provider storage.

File | Contents
---|---
`exFlow/providers.json` | Registered models, endpoints, protocol and credential requirements
`exFlow/exollmai-servers.json` | Up to 32 recently discovered ExoLlmAI server URLs
`exFlow/credentials.json` | AES-256-GCM encrypted credentials for validated connections
`exoflow/credentials.key` | [Platform-protected vault key](KEYRING.md) or the private-file fallback on headless Linux

The paths above are relative to `~/exocore/` on Linux. The files are created as needed. Existing registrations at `exoflow/providers.json` remain readable until the first successful registration writes the new catalog. Earlier memory-only keys cannot be recovered after exit.

On Linux, credential storage requires owner-only directories and files. Newly created directories use mode 0700 and files use 0600. Native file and search tools exclude both roots. When Linux uses the private-file fallback, a process with your OS account privileges can read both the key and the encrypted file. Treat backups containing both as sensitive. Do not include provider files in a project, sync them to public storage or share them in bug reports.

Confirmed `/reset` clears saved URLs, registrations, encrypted credentials and the local key together with other app data. Environment variables are managed outside ExoFlow. If the credential file is damaged or its local key is missing, restore the matching pair from a private backup. ExoFlow refuses to silently replace an unreadable credential file.

## Restoring work

The current launch folder remains the workspace when a restored conversation was saved elsewhere. ExoFlow shows a warning in this case. To continue with the earlier folder, launch the executable from that folder and pass its conversation ID.

- Run `exoflow --convo` to browse sessions or `exoflow --convo ID` to resume one directly. Use `/search words` to match an ID, title, or message across saved conversations. ExoFlow keeps the latest 100 matches in the menu and reads each transcript separately.
- Session JSON and previous good copies live under `sessions/`. Use `/checkpoint` before experimenting and `/restore ID` to branch from a checkpoint. Exports are stored separately in `exports/`.
- Previous user requests live in `prompt-history.json`. If the file is damaged, ExoFlow reads the last valid `prompt-history.bak`. If both are unavailable, it tries recent session messages. Press Up on the first composer line. Edit and resend, or use Down to return to the draft. History retains up to 1,000 prompts within 4 MiB. If a single prompt exceeds the limit, ExoFlow preserves the earlier history.
- Global memory uses `memory/`. Workspace memory uses `projects/<workspace key>/memory.md`. The key derives from the canonical workspace path, so moving a workspace changes the key. Managed skills use the corresponding private `projects/<workspace key>/skills/` directory. Existing workspace memory and skill documents remain readable in place. Avoid redirecting storage through symlinks. Writes reject linked directories, Windows junctions and parent traversal.
- New settings and provider registrations use `settings.json` and `providers.json`. Optional local catalogs live in `models/free/`. See [provider setup](PROVIDERS.md). Logs and large tool artifacts stay private.
- The first migration imports missing supported records from prior XDG and home locations. The current destination wins on filename conflicts. Originals remain untouched. Reset does not remove those external originals. Back up the active private, provider and data folders before resetting or reinstalling.

## Native Android storage

[MainActivity](../../packaging/android/MainActivity.java) sets the Rust profile under the application's private files directory. The native app uses Android Keystore to protect the vault key. The APK does not mount Termux sessions or assume access to shared folders. Uninstalling it can discard app-private data. See [native Android setup](ANDROID_NATIVE.md) before testing an upgrade.

## Termux storage access

If shared access is unavailable, ExoFlow keeps data under the private root. In Termux use `exoflow --setup-storage`, review the [Termux storage request](https://github.com/termux/termux-tools/blob/master/scripts/termux-setup-storage.in), restart and run `exoflow --storage` again. A successful write probe selects the shared path for that process. When shared access returns, ExoFlow imports missing private fallback records, including new sessions created after a reset of both stores. Matching filenames in shared storage take priority. A reset can only clear the stores currently accessible. If Android denied shared storage access during a reset, old shared sessions may reappear after a grant. Do not store sensitive information in conversation text, tool output or memory. Anyone with access to [Android shared storage](https://developer.android.com/training/data-storage/shared) may be able to read those files. Device policy and Android version determine access and retention after uninstall.

Linux tests use a temporary home. They exercise an Android-style private and shared pair of directories, reset markers, migration, symlink rejection, damaged history, session search and backup recovery. Android runtime permissions, persistence across uninstall and Windows behavior require device verification.
