#!/usr/bin/env bash
# Verify cross-built assets on Linux. This does not start Windows executables.
set -euo pipefail
cd "$(dirname "$0")/.."
icon="$PWD/exoflow-app/assets/exoflow-256.png"
archive=false
if [[ ${1:-} == --zip ]]; then
    archive=true
    shift
fi
dist="$PWD/target/dist/split"
version=$(awk -F'"' '/^version =/ {print $2;exit}' exoflow-tui/Cargo.toml)
check_profile() (
    profile=$1
    base="windows-x86_64-$profile-v$version"
    exes=()
    files=(SHA256SUMS LICENSE)
    if [[ $profile != tui ]]; then
        exes+=(./exoflow-app.exe)
        for license in exoflow-app/assets/fonts/*.LICENSE; do files+=("${license##*/}"); done
    fi
    if [[ $profile != app ]]; then exes+=(./exoflow-tui.exe); fi
    cd "$dist/$base"
    for file in "${files[@]}" "${exes[@]}"; do
        [[ -f $file && ! -L $file ]] || { echo "Missing or linked file $file" >&2; exit 1; }
    done
    # Require exactly the selected binaries and checksums. Never follow paths from the manifest.
    shopt -s nullglob nocaseglob
    found=(./*.exe)
    [[ ${#found[@]} == ${#exes[@]} ]] || { echo "Unexpected binaries in $base" >&2; exit 1; }
    sha256sum -- "${exes[@]}" | LC_ALL=C sort | cmp - <(LC_ALL=C sort SHA256SUMS)
    for exe in "${exes[@]}"; do
        name=${exe#./}
        info=$(LC_ALL=C file -b "$name")
        [[ $info == *'PE32+'* && $info == *'x86-64'* ]] || exit 1
        case "$name" in
            exoflow-tui.exe) [[ $info == *'(console)'* ]] || exit 1 ;;
            exoflow-app.exe)
                [[ $info == *'(GUI)'* ]] || exit 1
                # The egui window embeds the same PNG elsewhere. Check only PE resources.
                python3 - "$name" "$icon" <<'PYTHON'
import pathlib, struct, sys
exe, icon = (pathlib.Path(name).read_bytes() for name in sys.argv[1:])
pe = struct.unpack_from("<I", exe, 0x3c)[0]
count, opt = struct.unpack_from("<H12xH", exe, pe + 6)
for i in range(count):
    header = pe + 24 + opt + i * 40
    if exe[header:header+8].rstrip(b"\0") == b".rsrc":
        size, start = struct.unpack_from("<II", exe, header + 16)
        resources = exe[start:start + size]
        if icon in resources:
            break
else:
    raise SystemExit("Official launcher icon missing from PE resources")
PYTHON
                ;;
        esac
        imports=$(LC_ALL=C objdump -p "$name" | awk '/DLL Name:/{print tolower($NF)}')
        if grep -Eq '^(libgcc|libstdc|libwinpthread|flutter|dart)' <<<"$imports";then
            echo "Unexpected runtime dependency in $profile/$name" >&2
            exit 1
        fi
        if [[ $profile == tui ]] && grep -Eiq '^(opengl32|vulkan-1|d3d[0-9]+)\.dll$' <<<"$imports";then
            echo 'Graphics dependency in the standalone TUI' >&2
            exit 1
        fi
        echo "Checked $profile/$name ($(stat -c %s "$name") bytes)"
    done
    if "$archive"; then
        stage=$(mktemp -d "$dist/.zip.XXXXXXXX")
        trap 'rm -rf -- "$stage"' EXIT
        file="ExoFlow-$base.zip"
        zip -Xq "$stage/$file" "${exes[@]}" "${files[@]}"
        unzip -tq "$stage/$file"
        (cd "$stage"; sha256sum "$file" > "$file.sha256")
        mv "$stage/$file" "$stage/$file.sha256" "$dist/"
        echo "$dist/$file"
    fi
)
if (( $# )); then
    for profile in "$@"; do
        case "$profile" in tui|app|both) check_profile "$profile";; *) exit 2;; esac
    done
else
    for profile in tui app both; do check_profile "$profile"; done
fi
