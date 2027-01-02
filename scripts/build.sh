#!/usr/bin/env bash
# Select independent Cargo projects. Android ships the TUI as a guest executable.
set -euo pipefail
cd "$(dirname "$0")/.."
profile=${1:-}
platform=${2:-linux}
if [[ -z $profile && -t 0 ]]; then
    printf '1. TUI only\n2. Application only\n3. Both\n'
    read -r -p 'Choose a profile [1-3] ' profile
fi
case $profile in
    1|tui) profile=tui;;
    2|app) profile=app;;
    3|both) profile=both;;
    *) echo 'Usage: scripts/build.sh tui|app|both linux|windows|android [arm64|arm|x86|x86_64] [debug|release]' >&2; exit 2;;
esac
case $platform in
    android)
        case ${3:-arm64} in
            arm64|arm64-v8a) abi=arm64-v8a; host=aarch64-unknown-linux-gnu;;
            arm|armeabi-v7a) abi=armeabi-v7a; host=armv7-unknown-linux-gnueabihf;;
            x86) abi=x86; host=i686-unknown-linux-gnu;;
            x86_64) abi=x86_64; host=x86_64-unknown-linux-gnu;;
            *) echo 'Unsupported Android ABI' >&2; exit 2;;
        esac
        export CARGO_TARGET_DIR="$PWD/target/$abi-ubuntu"
        export EXOFLOW_GUEST_DIR="$PWD/target/guest-$abi"
        cargo build --release --locked --manifest-path exoflow-tui/Cargo.toml --target "$host" --bin exoflow-tui
        if [[ $profile == tui ]];then
            echo "$CARGO_TARGET_DIR/$host/release/exoflow-tui"
            exit
        fi
        python3 -B exoflow-app/scripts/prepare-proot.py --abi "$abi"
        args=()
        python3 -B exoflow-app/scripts/prepare-ubuntu.py --abi "$abi" --output "$EXOFLOW_GUEST_DIR" --tui "$CARGO_TARGET_DIR/$host/release/exoflow-tui" "${args[@]}"
        export CARGO_TARGET_DIR="$PWD/target/android"
        exec exoflow-app/scripts/android.sh "$abi" "${4:-debug}";;
    windows)
        export EXOFLOW_INSTALL_PROFILE="$profile" CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target/windows}"
        case ${3:-x86_64} in
            x86_64) target=x86_64-pc-windows-gnu;;
            x86) target=i686-pc-windows-gnu;;
            *) echo 'Windows requires x86 or x86_64' >&2; exit 2;;
        esac
        for name in tui app;do
            if [[ $profile == both || $profile == "$name" ]]; then
                cargo build --locked --release --target "$target" --manifest-path "exoflow-$name/Cargo.toml" --bin "exoflow-$name"
            fi
        done
        exec scripts/package.sh "$profile" windows "$CARGO_TARGET_DIR/$target/release";;
    linux)
        if [[ ${3:-} == x86 ]]; then
            export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
            for name in tui app; do
                if [[ $profile == both || $profile == "$name" ]]; then
                    cargo build --release --locked --target i686-unknown-linux-gnu --manifest-path "exoflow-$name/Cargo.toml" --bin "exoflow-$name"
                fi
            done
            EXOFLOW_DEB_ARCH=i386 CARGO_TARGET_DIR="$CARGO_TARGET_DIR/i686-unknown-linux-gnu" exec scripts/build-linux.sh "$profile" --package-only
        fi
        [[ -z ${3:-} || $3 == "$(uname -m)" ]] || exit 2
        exec scripts/build-linux.sh "$profile";;
    *) echo 'Select linux, windows or android' >&2; exit 2;;
esac
