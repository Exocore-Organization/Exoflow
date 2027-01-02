# ExoFlow Android with Ubuntu

## Release packages

Use the signed `org.exocore.exoflow` APK matching the Android system ABI. Verify the download against SHA256SUMS. Use the same package ID, ABI and certificate for updates.

| Device | APK architecture | Build argument | Ubuntu guest |
|---|---|---|---|
| ARM 64-bit | aarch64 | arm64 | arm64 |
| ARM 32-bit | arm | arm | armhf |
| Intel 64-bit | x86_64 | x86_64 | amd64 |
| Intel 32-bit | x86 | x86 | i386 |

Use `scripts/build.sh app android <argument> release` with a matching Linux GNU compiler, Android Rust target and release signing configuration. Each package includes only its own guest and native libraries. The i386 guest is a minimal filesystem assembled from pinned Ubuntu packages with Bash and core utilities. It does not include apt. Test each APK with `exoflow-app/packaging/android/check.sh` and `EXOFLOW_TEST_APK=/absolute/path.apk python3 exoflow-app/tests/guest_apk.py`. Linux user-mode QEMU checks the packaged shell and TUI. Verify Android installation, PRoot, graphics, keyboard and lifecycle separately on the intended device.

On Android, use the arrow button to send. Enter inserts a line break. On narrow screens the chevron beside Send toggles pet and effort shortcuts. Edit replaces the selected turn and regenerates the answer. Later messages are removed from the active branch after saving a checkpoint. Changes already made to files remain on disk.

For desktop packages, use `scripts/build.sh both linux x86` or `scripts/build.sh both linux x86_64` on an amd64 host with the corresponding toolchain and sysroot. Use `scripts/build.sh both windows x86` or `scripts/build.sh both windows x86_64` with MinGW. Package the resulting executables using the command in `packaging/windows/ExoFlow.nsi`.

## Try the local build

Use `target/dist/ExoFlow-app-android-arm64-v8a-debug.apk`. The older APK without `-app-` is a different build. This local debug package uses `org.exocore.exoflow.debug` to coexist with the original app. Use a 64-bit ARM Android phone with Android 9 or newer and OpenGL ES 3.0. The manifest targets SDK 36.

1. Install the signed debug APK. No desktop connection, root, separate Termux application or distribution download is required.
2. Open ExoFlow Agent. Read the setup explanation, select the consent checkbox and tap **Install Ubuntu + TUI**. Allow notifications so that the runtime remains visible and can be stopped.
3. Wait for the verification counter. Enter a name when the local backend connects. The TUI has its own Ubuntu home and starts in `/home/exoflow/workspace`.
5. Test with a disposable task such as “Create hello.txt containing hello, read it back, and report its contents.” Review permission prompts. Verify the file in the workspace and the result in the conversation.
6. Put the app in the background. Check the running notification and return through **Open**. Use **Stop** to end the local session. Reopen the app, review the auto-start preference, start the runtime and verify the workspace file is still present.

For an existing debug installation, use the same debug signing key to preserve its data. An incompatible signature needs investigation. Do not remove the original app. Uninstalling this test package removes its private Ubuntu data.

## Build on Linux

Use a current Rust toolchain, JDK, Android platform 36, build tools 35.0.0, NDK 28.2.13676358, Python 3, curl, dpkg-deb and a GNU ARM64 cross compiler with an Ubuntu-compatible glibc sysroot. The TUI uses the GNU target and the graphical library uses the NDK target. Keep credentials outside the checkout.

```bash
export JAVA_HOME=/path/to/jdk
export ANDROID_SDK_ROOT="$HOME/Android/Sdk"
export ANDROID_NDK_HOME="$ANDROID_SDK_ROOT/ndk/28.2.13676358"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc
export CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc
export AR_aarch64_unknown_linux_gnu=aarch64-linux-gnu-ar
export CARGO_BUILD_JOBS=1
rustup target add aarch64-unknown-linux-gnu aarch64-linux-android
scripts/build.sh app android arm64 debug
bash exoflow-app/packaging/android/check.sh
EXOFLOW_GUEST_DIR="$PWD/target/guest" cargo test --locked --release --manifest-path exoflow-app/Cargo.toml --test ubuntu -- --ignored
python3 -B exoflow-app/tests/guest_apk.py
```



## Runtime design and limits

- [Ubuntu Base ARM64, ARMHF and AMD64](https://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release/) and the Ubuntu CA bundle have pinned hashes. The build flattens ELF files into the APK native library directory and records per-file hashes and guest paths. Android installs these files. The app stages data, verifies the manifest, creates links and activates the finished tree. The versioned rootfs is separate from the persistent home. Repair replaces generated Ubuntu data and preserves user files in the home.
- PRoot runs the packaged Linux executables in the app sandbox. See [PRoot sources and notices](PROOT_SOURCES.md). The guest uses the active network's numeric DNS addresses and the Ubuntu CA bundle. This is a minimal Ubuntu Base installation. It includes Bash and core tools. It does not guarantee arbitrary downloaded programs, compilers, package-manager operations or Linux daemons will run under Android policy.
- A foreground service holds a visible notification. If a connected TUI crashes, the supervisor allows two bounded restart attempts without replaying the previous request. Explicit Stop cancels the runtime. There is no boot receiver or hidden service restart. OS process termination can still interrupt the session.
- The local key stays private and enters the guest through a one-use stdin pipe. The Ubuntu session does not open the external pairing listener. PRoot is a path translation layer, not a separate security boundary. Tool approvals still matter.
- Real-device checks remain necessary for OEM restrictions, 16 KiB page devices, native executable mapping, PRoot tracing, IME, notifications, DNS changes, power management, stop and repair. No Play distribution approval, upgrade from Flutter, automatic APK update or physical device compatibility has been demonstrated.

## Device diagnostics

With one authorized device connected over ADB, run `exoflow-app/scripts/check-device.sh running` after setup and `exoflow-app/scripts/check-device.sh stopped` after notification Stop. These read service state only. A foreground service alone does not prove the TUI is responding. Confirm a real task and inspect the workspace.

Android documents [execution restrictions for writable app data](https://developer.android.com/about/versions/10/behavior-changes-10#execute-permission) and [foreground service types](https://developer.android.com/develop/background-work/services/fgs/service-types#special-use). The APK uses installed native libraries and a declared special-use service. The separately verified archive pins and the APK signature do not establish compatibility with every phone.
