#!/usr/bin/env bash
# Native Linux. The two Cargo manifests remain independent, even for a combined DEB.
set -euo pipefail
cd "$(dirname "$0")/.."
export LC_ALL=C
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-"$PWD/target"}
dist="$PWD/target/dist/split"
profile=${1:-both}
case "$profile" in
    tui|app|both|all) ;;
    *) echo 'Usage: scripts/build-linux.sh [tui|app|both|all] [--package-only]' >&2; exit 2 ;;
esac
if [[ ${2:-} != "" && $2 != --package-only || $# -gt 2 ]]; then
    echo 'Use --package-only for prebuilt release binaries.' >&2
    exit 2
fi
arch_host=$(uname -sm)
if [[ ${2:-} == --package-only && ${EXOFLOW_DEB_ARCH:-} == i386 ]]; then
    arch_host='Linux i686'
fi
case "$arch_host" in
    'Linux i686') arch=x86; debarch=i386; machine="Intel 80386" ;;
    'Linux x86_64') arch=x86_64; debarch=amd64; machine="Advanced Micro Devices X86-64" ;;
    'Linux aarch64') arch=aarch64; debarch=arm64; machine=AArch64 ;;
    *) echo "Requires x86, x86-64 or ARM64 Linux." >&2; exit 2 ;;
esac
version_of() {
    awk -F'"' '/^version =/ {print $2;exit}' "$1/Cargo.toml"
}
version=$(version_of exoflow-tui)
[[ $version == "$(version_of exoflow-app)" && $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || {
    echo 'Use matching X.Y.Z versions for the terminal and client.' >&2
    exit 2
}
mkdir -p "$dist"
if [[ ${2:-} != --package-only ]]; then
    for name in tui app; do
        if [[ $profile == both || $profile == all || $profile == "$name" ]]; then
            cargo build --locked --release --manifest-path "exoflow-$name/Cargo.toml" --bin "exoflow-$name"
        fi
    done
fi
package() (
    profile=$1
    case "$profile" in
        both) name=exoflow; binaries=(exoflow-tui exoflow-app) ;;
        *) name=exoflow-$profile; binaries=("$name") ;;
    esac
    scratch=$(mktemp -d "$dist/.package.XXXXXX")
    trap 'rm -rf -- "$scratch"' EXIT
    tree=$scratch/root
    mkdir -p "$tree/DEBIAN" "$tree/usr/bin" "$tree/usr/share/doc/$name"
    install -m 644 LICENSE "$tree/usr/share/doc/$name/copyright"
    for binary in "${binaries[@]}"; do
        src="$CARGO_TARGET_DIR/release/$binary"
        [[ -x $src && ! -L $src ]] || { echo "Missing release executable $src" >&2; exit 1; }
        readelf --file-header "$src" | grep -F 'Machine:' | grep -F -- "$machine" >/dev/null
        install -m 755 "$src" "$tree/usr/bin/"
    done
    glibc=$(readelf --version-info "$tree"/usr/bin/* | grep -oE 'GLIBC_[0-9.]+' |
        sed 's/^GLIBC_//' | sort -V | tail -n1)
    [[ $glibc =~ ^[0-9]+\.[0-9]+(\.[0-9]+)?$ ]] || exit 1
    deps="libc6 (>= $glibc), libgcc-s1"
    if [[ $profile != app ]]; then
        ln -s exoflow-tui "$tree/usr/bin/exoflow"
        mkdir -p "$tree/usr/share/exoflow"
        printf '%s\n' "$profile" > "$tree/usr/share/exoflow/profile"
        deps+=", ca-certificates"
    else
        deps+=", exoflow-tui (= $version)"
    fi
    if [[ $profile != tui ]]; then
        install -Dm644 packaging/debian/exoflow.desktop "$tree/usr/share/applications/exoflow.desktop"
        install -Dm644 exoflow-app/assets/exoflow-256.png "$tree/usr/share/pixmaps/exoflow.png"
        install -m644 exoflow-app/assets/fonts/*.LICENSE "$tree/usr/share/doc/$name/"
        deps+=", libgl1, libegl1, libxkbcommon0, libx11-6 | libwayland-client0"
    fi
    if [[ $profile == both ]]; then conflicts="exoflow-tui, exoflow-app"; else conflicts=exoflow; fi
    cat > "$tree/DEBIAN/control" <<EOF
Package: $name
Version: $version
Architecture: $debarch
Section: devel
Priority: optional
Maintainer: Exocore Organization
Depends: $deps
Conflicts: $conflicts
Replaces: $conflicts
Description: ExoFlow Agent ($profile)
 Native Rust terminal and graphical client with a local agent runtime.
EOF
    if [[ $profile != app ]]; then echo 'Recommends: libsecret-tools' >> "$tree/DEBIAN/control"; fi
    chmod 755 "$tree" "$tree/DEBIAN"
    file=exoflow-linux-$arch-deb-$profile-v$version.deb
    export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct 2>/dev/null || date +%s)}
    dpkg-deb -Zxz -z3 --root-owner-group --build "$tree" "$scratch/$file"
    (cd "$scratch"; sha256sum "$file" > "$file.sha256")
    mv "$scratch/$file" "$scratch/$file.sha256" "$dist/"
    echo "$dist/$file"
)
if [[ $profile == all ]]; then
    for kind in both tui app; do package "$kind"; done
else
    package "$profile"
fi
