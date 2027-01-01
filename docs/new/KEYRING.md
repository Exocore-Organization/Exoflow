# Linux desktop keyring

The Rust TUI and GUI share one provider vault. The vault encrypts provider credentials and saved pairing credentials together. On a graphical Linux desktop, ExoFlow can keep the vault key in the user's Secret Service collection.

## Enable Secret Service

Install your distribution's `secret-tool` package and a Secret Service provider such as GNOME Keyring. On Debian the client package is `libsecret-tools`. Sign in to your desktop and unlock its default collection.

ExoFlow automatically selects Secret Service for new keys and existing private file keys when it finds all three prerequisites.

- The session has a nonempty `DISPLAY` or `WAYLAND_DISPLAY`.
- `DBUS_SESSION_BUS_ADDRESS` points to a local Unix bus.
- `/usr/bin/secret-tool` is a root-owned executable regular file without group or world write access.

To require the keyring even in a terminal without a graphical display, run either entry point with the following setting.

```sh
export EXOFLOW_KEYRING=secret-service
exoflow
```

The setting requires access to the local user bus, helper and keyring. A failed lookup does not generate a replacement key. In automatic mode, profiles missing any prerequisite may still use the existing private file backend. Protect that profile directory and keep it off shared storage. The file backend provides no isolation from other processes acting as the user.

## Migration and recovery

On the next vault access, ExoFlow stores the existing key, reads it back and checks the bytes before atomically replacing the old private `credentials.key` with a versioned handle. The existing encrypted `credentials.json` and provider settings remain in place. A migrated profile requires its original Secret Service item, including when accessed over SSH or from a headless job. Copying the profile alone does not migrate that item.

If the desktop is locked, unlock the collection and retry. If the helper or bus is unavailable, restore those prerequisites in the same user session. If the item was deleted, recover the matching keyring and vault backups. Preserve the files while troubleshooting. The application's credential reset attempts to clear only the item associated with that profile. An unavailable or missing item can prevent reset.

## Handling and verification

The helper receives key material over a pipe. The label is **ExoFlow Agent credential key**. Its lookup attributes contain the application name and a random per-vault identifier. Each call has a five-second timeout and a 256-byte output limit. Other applications with access to the same unlocked collection may be able to retrieve its entries.

See the [Debian secret-tool manual](https://manpages.debian.org/trixie/libsecret-tools/secret-tool.1.en.html) for helper behavior and the [Secret Service specification](https://specifications.freedesktop.org/secret-service-spec/latest/) for collections and sessions.

The automated Linux tests cover malformed handles, size limits, timeout and excess output. A separate local test used an isolated D-Bus session and temporary GNOME keyring with Debian libsecret-tools 0.21.7-1 extracted into a private test directory. Only the test copy redirected the trusted helper path and owner to that directory and user. Binary round trips, independent handles, scoped deletion, missing-key rejection and strict mode without a bus passed. The host had no system-installed `secret-tool`, so a real desktop's default collection and its unlock prompts remain untested.
