# Official ExoFlow updates

> The split GUI and terminal use the same signed manifest format. The app links only the updater library, using the HTTP and signature libraries already included in the client. All provider and tool activity stays in the TUI.

The [Rust updater](../../exoflow-tui/crates/exoflow-updater/) is shared by the native app and terminal. This checkout has no production release trust key. Checks use the [official repository](https://github.com/Exocore-Organization/Exoflow/releases) anonymously. They cannot see private or unpublished releases. They never reuse chat credentials or call a model. Downloading and installing a newer build require a trusted public key pinned when the current client was compiled. A key in an API response, workspace or runtime setting cannot enable installation.

## Check and install

Open **Settings → About ExoFlow → Check for updates**. The page shows the installed version, optional Android build number and release channel. A verified newer release adds notes, download size and potential savings. Save your work, then choose **Update** to download the displayed package or delta, verify the final bytes and open the platform installer. Android still requires package confirmation. After a successful Android replacement or a successful Windows or Debian installer exit, reopen ExoFlow manually. Standalone Linux binaries and Debian hosts without pkexec still require manual installation. **Cancel** leaves resumable data. **Later** defers that version for this session until a manual check. Choose **Full package** to recover from a failed patch.

New app profiles check at launch and daily while active. **Check automatically** preserves a saved opt-out. A verified newer release opens a dialog with **Update** and **Later**. Deferrals expire with the app process. The app checks for overdue work when the window resumes. This setting never downloads or installs packages automatically. The GUI stores its preferences and verified files under `runtime/updates` in private app storage. Errors back off from one minute to the smaller of 64 minutes and the configured interval. Stable is the default channel.

| Interactive command | Effect |
| --- | --- |
| `/update status` | Inspect the local cache |
| `/update check` | Query the official repository |
| `/update download` | Stage a matching direct patch or the full package |
| `/update full` | Request a full package |
| `/update install` | Verify cached bytes again and hand off |
| `/update cancel` | Cancel an active operation in this process |
| `/update beta` or `/update stable` | Save the release channel |
| `/update interval 6` | Set the check interval in hours, from 1 to 168, default 12 |

The standalone equivalent is `exoflow --update ACTION`, for example `exoflow --update check`. Interrupt a standalone transfer and run `download` again to resume it.

## Trust and recovery

1. The client queries the first 100 GitHub releases over HTTPS and caches the ETag and response under `updates/` in the private configuration directory. It ignores drafts, invalid tags and versions with build metadata. Stable excludes prereleases. Same-version installs and downgrades are rejected.
2. A signed schema 1 manifest binds the exact package ID, OS, ABI, profile, version, asset URLs, SHA-256 hashes and sizes. Every delta includes the required base version, size and hash. The client checks the Ed25519 signature and release asset inventory. Manifest size is limited to 64 KiB and package size to 2 GiB.
3. A delta is eligible only when it is smaller than the full package and the original file matches exactly. The client uses one direct patch, including across skipped versions. Missing, modified or incompatible bases require the full package.
4. An exclusive lock protects staging. Transfers use digest-named `.part` files. The client checks the returned byte range or restarts when a server sends a full response. It verifies the download and reconstructs a patch into a temporary file. Only matching final bytes are promoted. The client verifies the package again before handing it to the installer.
5. Keep the previous installation and cached package until installation succeeds. The updater does not overwrite the running program or assume that launching an installer means success. Automatic post-install cache pruning is pending. Retain the current version's exact installer for future patches.

| Target | Base and handoff |
| --- | --- |
| Linux `cli tui` or `app app` | The standalone executable is the base. Close ExoFlow before replacing the executable with the verified file shown by the client. |
| Linux `deb tui`, `deb app` or `deb both` | The exact cached DEB is required for deltas. The client reads `/usr/share/exoflow/profile` for binaries under `/usr/bin` and checks package metadata before package-manager handoff. |
| Android `apk app` | Only an exact installed base APK can be patched. A split or different base must fall back to a compatible full package. The app validates the package name, signing certificates and increasing Android build number. Android requires permission to install packages and a [PackageInstaller confirmation](https://developer.android.com/reference/android/content/pm/PackageInstaller.SessionParams#setRequireUserAction(int)). A debug build with a different application ID cannot install a production update over itself. |
| Windows `exe tui`, `exe app` or `exe both` | Supply a signed installer and cache the exact previous installer for deltas. The installer owns safe replacement. Set `EXOFLOW_INSTALL_PROFILE=both` when compiling for a combined installer. |

## Prepare a release locally

Run the following commands from `exoflow-tui/` in the checkout. They do not publish. Keep the owner's Ed25519 PKCS#8 signing key outside the checkout in protected storage. Generate a key only when establishing a new release identity. Changing the key makes updates unverifiable by clients pinned to the old key.

```sh
scripts/update-release.sh keygen /absolute/private/exoflow.pk8
scripts/update-release.sh public /absolute/private/exoflow.pk8
```

Set `EXOFLOW_RELEASE_PUBLIC_KEY` to the independently confirmed 64-character hexadecimal public key **before building**. Pin the same key in the verification job. Set `KEY` to the absolute private key path on the signing host only. Set `VERSION` to the exact package version without the leading `v` in the TUI, app and updater Cargo manifests and `OUT` to a new output directory. Use final platform-signed bytes when preparing packages.

Example for the standalone Linux x86-64 terminal, with two retained bases.

```sh
export CARGO_TARGET_DIR="$PWD/target"
cargo build --release --locked -p exoflow-tui --bin exoflow-tui
scripts/update-release.sh sign "$KEY" linux x86_64 cli tui "$VERSION" \
  target/release/exoflow-tui "$OUT" "$RECENT_VERSION" "$RECENT_FILE" \
  "$ANCHOR_VERSION" "$ANCHOR_FILE"
scripts/update-ci.sh linux x86_64 cli tui "$VERSION" "$OUT" \
  "$RECENT_VERSION" "$RECENT_FILE" "$ANCHOR_VERSION" "$ANCHOR_FILE"
```

For a first release omit the base pairs in both commands. Retain up to three recent exact artifacts and one older compatibility anchor per target. The generator emits only beneficial patches. Preserve the exact generated filenames for the signed JSON envelope, versioned package, `.exopatch` files and `.sha256` list. The tag must be `v` followed by the manifest version.

The signing script checks Git origin and the package versions. It uses `readelf` for standalone Linux builds and `dpkg-deb` for Debian package identity and profile. Android requires `apksigner`, `aapt`, the original `dev.exocode.exocode_mobile` identity, a single matching ABI and `EXOFLOW_ANDROID_CERT_SHA256`. Windows requires `osslsigncode` and `EXOFLOW_WINDOWS_CERT_SHA256`. Verify the installer payload architecture and profile separately on Windows. The platform signing certificates and update manifest key are independent.

## Verification and remaining work

`scripts/update-ci.sh` runs formatting, strict Clippy and offline unit tests. With release arguments it also checks the signed bundle, reconstructs patches from supplied bases and verifies checksums. The optional network check reads release metadata only. Check the GUI dependency combination separately with `cargo test --locked -p exoflow-updater --no-default-features --features native-client`.

```sh
cargo test --locked -p exoflow-updater live_official_release_check -- --ignored --nocapture
```

The local Linux trial used a disposable key and a synthetic change from 13,946,720 to 13,946,740 bytes. The 63,221-byte patch reconstructed the target and verification rejected changed bytes. Eight offline tests passed. A separate live metadata check observed `v0.1.0`. No production key was configured, no release was published and no production installer was run. End-to-end signed release delivery, platform installer failure recovery and physical Android testing remain release checks.
