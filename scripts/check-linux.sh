#!/usr/bin/env bash
# Verify a selected split Linux DEB in a temporary profile. App-only tests
# also need the companion TUI DEB beside it, as declared by the package.
set -euo pipefail
pkg=$(realpath -e -- "${1:?Pass a Linux DEB and optionally a new screenshot directory}")
captures=
if [[ -n ${2:-} ]]; then captures=$(realpath -m -- "$2"); fi
cd "$(dirname "$0")/.."
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
export HOME="$stage/home" XDG_DATA_HOME="$stage/data" XDG_CONFIG_HOME="$stage/config"
export XDG_CACHE_HOME="$stage/cache" XDG_RUNTIME_DIR="$stage/runtime"
mkdir -m700 "$HOME" "$XDG_RUNTIME_DIR"
unset EXOFLOW_HOME EXOFLOW_DATA_DIR EXOCODE_HOME EXOFLOW_PROVIDER_DIR EXOFLOW_KEYRING
unset DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS EXOCODE_API_KEY
extract() (
    cd "$(dirname -- "$1")"
    file=$(basename -- "$1")
    sha256sum -- "$file" | cmp - "$file.sha256"
    [[ $(dpkg-deb -f "$file" Architecture) == "$(dpkg --print-architecture)" ]]
    dpkg-deb --extract "$file" "$stage/root"
)
extract "$pkg"
bin=$stage/root/usr/bin
case "$(dpkg-deb -f "$pkg" Package)" in
    exoflow)
        profile=both
        test -x "$bin/exoflow-app" && test -x "$bin/exoflow-tui" || exit 1 ;;
    exoflow-tui)
        profile=tui
        test ! -e "$bin/exoflow-app" ;;
    exoflow-app)
        profile=app
        test -x "$bin/exoflow-app"
        test ! -e "$bin/exoflow-tui"
        tui=${pkg/-deb-app-/-deb-tui-}
        test "$(dpkg-deb -f "$tui" Package)" = exoflow-tui
        test "$(dpkg-deb -f "$tui" Version)" = "$(dpkg-deb -f "$pkg" Version)"
        extract "$tui" ;;
    *) echo "Unknown package" >&2; exit 1 ;;
esac
test -x "$bin/exoflow-tui"
test "$(readlink "$bin/exoflow")" = exoflow-tui
test "$(cat "$stage/root/usr/share/exoflow/profile")" = "${profile/app/tui}"
"$bin/exoflow" --version
"$bin/exoflow-tui" --help | grep -F -- '--allow-remote'
deps=$(readelf -d "$bin/exoflow-tui")
if grep -E 'NEEDED.*(libX11|libwayland|libGL|libvulkan)' <<< "$deps"; then
    echo 'Unexpected GUI dependencies in the standalone terminal.' >&2
    exit 1
fi
if [[ $profile != app ]]; then
    python3 -B exoflow-tui/tests/measure_pty.py "$bin/exoflow-tui"
fi
if [[ $profile != tui ]]; then
    test -f "$stage/root/usr/share/applications/exoflow.desktop"
    cmp exoflow-app/assets/exoflow-256.png "$stage/root/usr/share/pixmaps/exoflow.png"
fi
