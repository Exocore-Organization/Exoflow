#!/usr/bin/env bash
# CI/local verification for a prepared, fully signed release directory.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --check -p exoflow-updater
cargo clippy --locked -p exoflow-updater --all-features --all-targets -- -D warnings
cargo test --locked -p exoflow-updater --all-features
if (( $# )); then
    [[ $# -ge 6 ]] || { echo 'Use OS ABI KIND PROFILE VERSION DIRECTORY [BASE_VERSION BASE_FILE]...' >&2; exit 2; }
    scripts/update-release.sh verify "${EXOFLOW_RELEASE_PUBLIC_KEY:?Set a pinned verification key}" "$@"
    (cd "$6" && sha256sum --check --strict "exoflow-$1-$2-$3-$4.sha256")
fi
