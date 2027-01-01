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
    *) echo 'Usage: scripts/build.sh tui|app|both linux|windows|android [arm64] [debug|release]' >&2; exit 2;;
esac
case $platform in
    android)
        [[ ${3:-arm64} == arm64 || ${3:-} == arm64-v8a ]] || { echo 'Android requires arm64' >&2; exit 2; }
        export CARGO_TARGET_DIR="$PWD/target/arm64-ubuntu"
        cargo build --release --locked --manifest-path exoflow-tui/Cargo.toml --target aarch64-unknown-linux-gnu --bin exoflow-tui
        if [[ $profile == tui ]];then
            echo "$CARGO_TARGET_DIR/aarch64-unknown-linux-gnu/release/exoflow-tui"
            exit
        fi
        python3 -B exoflow-app/scripts/prepare-proot.py
        args=()
        python3 -B exoflow-app/scripts/prepare-ubuntu.py "${args[@]}"
        export CARGO_TARGET_DIR="$PWD/target/android"
        exec exoflow-app/scripts/android.sh arm64 "${4:-debug}";;
    windows)
        export EXOFLOW_INSTALL_PROFILE="$profile" CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target/windows}"
        target=x86_64-pc-windows-gnu
        for name in tui app;do
            if [[ $profile == both || $profile == "$name" ]]; then
                cargo build --locked --release --target "$target" --manifest-path "exoflow-$name/Cargo.toml" --bin "exoflow-$name"
            fi
        done
        exec scripts/package.sh "$profile" windows "$CARGO_TARGET_DIR/$target/release";;
    linux) exec scripts/build-linux.sh "$profile";;
    *) echo 'Select linux, windows or android' >&2; exit 2;;
esac
