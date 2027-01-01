#!/usr/bin/env bash
# Package existing final binaries without mutating the build output.
set -euo pipefail
cd "$(dirname "$0")/.."
profile=${1:?profile}
platform=${2:?platform}
root=${3:?directory of built binaries}
version=$(awk -F'"' '/^version =/ {print $2;exit}' exoflow-tui/Cargo.toml)
dist="$PWD/target/dist/split"
mkdir -p "$dist"
case $profile in tui) bins=(exoflow-tui);; app) bins=(exoflow-app);;both) bins=(exoflow-tui exoflow-app);; *) exit 2;;esac
if [[ $platform == windows ]];then
    out="$dist/windows-x86_64-$profile-v$version"
    mkdir -p "$out"
    for bin in "${bins[@]}";do
        file "$root/$bin.exe" |grep -q 'PE32+.*x86-64'
        install -m 755 "$root/$bin.exe" "$out/"
    done
    if [[ $profile != tui ]];then install -m 644 exoflow-app/assets/fonts/*.LICENSE "$out/";fi
    cp LICENSE "$out/"
    (cd "$out";sha256sum ./*.exe >SHA256SUMS)
    echo "$out"
    exit
fi
[[ $platform == linux && ${root##*/} == release ]] || exit 2
export CARGO_TARGET_DIR="$(realpath "$root/..")"
exec scripts/build-linux.sh "$profile" --package-only
