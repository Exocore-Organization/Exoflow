#!/usr/bin/env bash
# Offline-only. Run from the repository root. No credentials or uploads.
set -euo pipefail
umask 077
root=$(cd -- "$(dirname -- "$0")/.." && pwd -P)
cd "$root"
tool() {
    cargo run -q --locked -p exoflow-updater --features release-tools --bin exoflow-release -- "$@"
}
if [[ ${1:-} == keygen || ${1:-} == public || ${1:-} == sign ]]; then
    key=$(realpath -m -- "${2:?Pass an absolute Ed25519 PKCS8 key path outside the repository}")
    [[ $2 == /* && $key != "$root"/* ]] || { echo "Use an absolute signing key path outside the worktree" >&2; exit 1; }
fi
if [[ ${1:-} == sign ]]; then
    [[ $# -ge 9 ]] || { echo "sign KEY OS ABI KIND PROFILE VERSION ARTIFACT DESTINATION [BASE_VERSION BASE_FILE]..." >&2; exit 2; }
    [[ -n ${EXOFLOW_RELEASE_PUBLIC_KEY:-} && $(tool public "$2") == "$EXOFLOW_RELEASE_PUBLIC_KEY" ]] || {
        echo "The release key must match EXOFLOW_RELEASE_PUBLIC_KEY" >&2; exit 1;
    }
    remote=$(git remote get-url origin)
    case "$remote" in
        https://github.com/Exocore-Organization/Exoflow.git|https://github.com/Exocore-Organization/Exoflow|git@github.com:Exocore-Organization/Exoflow.git) ;;
        *) echo "This worktree's origin differs from the pinned ExoFlow repository" >&2; exit 1 ;;
    esac
    for f in Cargo.toml crates/exoflow-updater/Cargo.toml;do
        [[ $(sed -nE 's/^version = "([^"]+)"$/\1/p' "$f" | head -1) == "$7" ]] || {
            echo "Release version and package version in $f must match" >&2; exit 1;
        }
    done
    case "$3/$5" in
        linux/deb)
            case "$4" in x86_64) arch=amd64;; aarch64) arch=arm64;; arm) arch=armhf;; x86) arch=i386;; *) exit 2;; esac
            [[ $(dpkg-deb -f "$8" Package) == exoflow && $(dpkg-deb -f "$8" Architecture) == "$arch" &&
               $(dpkg-deb -f "$8" Version) == "$7" && $(dpkg-deb --fsys-tarfile "$8" | tar -xOf - ./usr/share/exoflow/profile) == "$6" ]] || {
                echo "Debian package identity check failed" >&2; exit 1;
            }
            ;;
        android/apk)
            cert=${EXOFLOW_ANDROID_CERT_SHA256:?Set the expected SHA-256 of the original Android signing certificate}
            digest=$(apksigner verify --print-certs "$8" | sed -n 's/^Signer #1 certificate SHA-256 digest: //p')
            [[ ${digest,,} == "${cert,,}" ]] || { echo "Android signing identity mismatch" >&2; exit 1; }
            case "$4" in aarch64) abi=arm64-v8a;; arm) abi=armeabi-v7a;; x86|x86_64) abi=$4;; *) exit 2;; esac
            info=$(aapt dump badging "$8")
            grep -F "package: name='dev.exocode.exocode_mobile'" <<<"$info" |grep -Fq "versionName='$7'" || exit 1
            grep -Fxq "native-code: '$abi'" <<<"$info" || { echo "Expected a single matching Android ABI" >&2; exit 1; }
            ;;
        windows/exe)
            # Use the original publisher's certificate file from the release host.
            fingerprint=${EXOFLOW_WINDOWS_CERT_SHA256:?Set the expected publisher certificate fingerprint}
            [[ $fingerprint =~ ^[0-9a-fA-F]{64}$ ]] || exit 2
            osslsigncode verify -require-leaf-hash "sha256:$fingerprint" -in "$8"
            ;;
        linux/cli|linux/app)
            case "$4" in x86_64) arch="Advanced Micro Devices X86-64";; aarch64) arch=AArch64;; arm) arch=ARM;; x86) arch="Intel 80386";; *) exit 2;; esac
            machine=$(LC_ALL=C readelf -h "$8" |sed -nE 's/^ +Machine: +//p')
            [[ $machine == "$arch" ]] || { echo "ELF architecture does not match" >&2; exit 1; }
            ;;
    esac
fi
tool "$@"
