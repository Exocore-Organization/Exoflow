# Android PRoot source and packaging record

ExoFlow uses the ARM64 Android build of PRoot as a separate process. The app does not require an installed Termux client. The Termux project supplies the Android binaries and the packaging recipes. No source, artwork or binary from the cl0udly client is used in these artifacts.

## Reproduce the host-side preparation

Run on a Debian or Ubuntu build host with Python 3, curl, dpkg-deb and the standard Debian common license texts. Run these commands from the repository root.

```sh
python3 -B exoflow-app/scripts/prepare-proot.py
python3 -B exoflow-app/scripts/prepare-proot.py --offline
```

The default output is `~/.cache/exoflow-native/apk-proot/`. Pass `--output /absolute/staging/directory` to prepare the same contents elsewhere. The script verifies pinned SHA-256 values for all inputs on every invocation, including cached files. It reads selected regular files from the archives. It never runs package installation scripts or downloaded source. If an upstream pool removes an old version, preserve the exact verified input cache or review a new version before changing the pins.

| Directory or artifact | Usage |
| --- | --- |
| `lib/` | Four Android native artifacts for `lib/arm64-v8a/` in the APK |
| `license/` | Notices and license texts for the APK assets |
| `ExoFlow-proot-sources.zip` | Source archives, component recipes, notices and the packaging helper for this set of PRoot artifacts |
| `source/` and `pool/` | Build inputs for offline reproduction. Keep outside the APK. |

Preserve the source archive beside the corresponding build. Before distributing, review the required source offer, build tooling, relinking rights, notices and licensing of the whole bundle. This component archive does not cover the Ubuntu filesystem or other APK components.

## Input provenance

The engineering build used the [Termux main archive](https://packages.termux.dev/apt/termux-main/dists/stable/) metadata dated 31 December 2026 at 09:49:13 UTC. GnuPG verified `InRelease` against the [Termux automatic builds key](https://github.com/termux/termux-packages/blob/43ab79fa444ea287132136a589d53047f0e70b3a/packages/termux-keyring/termux-autobuilds.gpg) with fingerprint `CC72CF8BA7DBFA0182877D045A897D96E57CF20C`. The signed index identified `main/binary-aarch64/Packages.bz2` with SHA-256 `fd5e5949d3487bacf52d86d87ee81b9646027cb961ddcf7ee7322c486846f7f5`. The package hashes in [prepare-proot.py](../../exoflow-app/scripts/prepare-proot.py) came from that index. The script uses those fixed hashes for repeat builds. It does not automatically trust or select newer packages.

| Component | Origin | Packaging and notices |
| --- | --- | --- |
| PRoot 5.1.107.107 and loader | [Upstream source](https://github.com/termux/proot/archive/v5.1.107.107.zip) · [recipe](https://github.com/termux/termux-packages/blob/43ab79fa444ea287132136a589d53047f0e70b3a/packages/proot/build.sh) | STMicroelectronics and contributors. GPL-2.0-or-later as stated in `src/cli/proot.c`. See `proot.txt`. |
| libtalloc 2.6.0 | [Samba source](https://www.samba.org/ftp/talloc/talloc-2.6.0.tar.gz) · [recipe](https://github.com/termux/termux-packages/blob/43ab79fa444ea287132136a589d53047f0e70b3a/packages/libtalloc/build.sh) | Andrew Tridgell, Stefan Metzmacher and contributors. The packaging metadata lists GPL-3.0. The library header in `talloc.c` specifies LGPL-3.0-or-later. See `libtalloc.txt` and `GPL-3.txt`. |
| libandroid-shmem 0.7 | [Upstream source](https://github.com/termux/libandroid-shmem/archive/refs/tags/v0.7.tar.gz) · [recipe](https://github.com/termux/termux-packages/blob/43ab79fa444ea287132136a589d53047f0e70b3a/packages/libandroid-shmem/build.sh) | Sergii Pylypenko and Fredrik Fornwall. BSD-3-Clause. See `libandroid-shmem.txt`. |

## Android packaging and verification

The helper names the ARM64 executable `libproot.so` and its static ARM64 loader `libproot_loader.so` for Android package installation. The 32-bit loader is excluded. For the three dynamic ELF files it replaces the original Termux library search directory with `$ORIGIN`. It changes the talloc library name in the PRoot dependency and in the talloc SONAME from `libtalloc.so.2` to `libtalloc.so`. These fixed-size substitutions preserve offsets and segment alignment. The script verifies the complete resulting bytes before staging. The launcher supplies the installed library directory, loader path and private temporary directory.

On Linux, a clean download and a cached preparation produced identical artifacts and source ZIP files. A deliberately altered copy of a DEB failed verification. Inspection with `readelf` confirmed an Android `/system/bin/linker64` interpreter for PRoot, ARM64 binaries, local library dependencies and 16 KiB alignment of every load segment. These checks do not prove an Android device can start the guest. Verify installation, startup, process lifecycle, the guest TUI, and supported commands on real devices with both [4 KiB and 16 KiB pages](https://developer.android.com/guide/practices/page-sizes). Android [restricts direct execution from writable app storage](https://developer.android.com/about/versions/10/behavior-changes-10#execute-permission). Leave unsupported workloads disabled and surface launch errors. Do not lower the target SDK to work around restrictions.
