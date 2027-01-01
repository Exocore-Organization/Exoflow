#!/usr/bin/env bash
# For older clients unable to reach the updater. Use only a verified release
# bundle produced by update-release.sh and the exact original APK.
set -euo pipefail
base=$(realpath "${1:?original APK}")
next=$(realpath "${2:?signed target APK}")
patch=$(realpath "${3:?verified direct exopatch}")
dest=$(realpath -m "${4:?output helper APK}")
cd "$(dirname "$0")/../packaging/android/patch"
sdk=${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}
bt="$sdk/build-tools/${ANDROID_BUILD_TOOLS:-35.0.0}"
ndk=${ANDROID_NDK_HOME:-$sdk/ndk/28.2.13676358}
cc="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android28-clang"
platform="$sdk/platforms/android-36/android.jar"
export PATH="${JAVA_HOME:?}/bin:$bt:$PATH"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work/classes" "$work/lib/arm64-v8a"
check_cert() {
    local digest
    digest=$(apksigner verify --print-certs "$1" | sed -n 's/^Signer #1 certificate SHA-256 digest: //p')
    [[ ${digest,,} == "${EXOFLOW_ANDROID_CERT_SHA256,,}" && -n $digest ]]
}
for apk in "$base" "$next"; do
    check_cert "$apk"
    aapt2 dump badging "$apk" > "$work/info"
    package=$(sed -n "s/^package: name='\([^']*\)'.*/\1/p" "$work/info")
    if [[ $apk == "$base" ]]; then
        case "$package" in org.exocore.exoflow|dev.exocode.exocode_mobile) ;; *) exit 1;; esac
        base_package=$package
    else
        [[ $package == org.exocore.exoflow ]]
    fi
    grep -Fxq "native-code: 'arm64-v8a'" "$work/info"
done
version=$(sed -n "s/^package: .*versionName='\([0-9.]*\)'.*/\1/p" "$work/info")
code=$(sed -n "s/^package: .*versionCode='\([0-9]*\)'.*/\1/p" "$work/info")
build=$(aapt2 dump badging "$base" | sed -n "s/^package: .*versionCode='\([0-9]*\)'.*/\1/p")
[[ -n $version && -n $build && $code -gt $build ]]
export EXOFLOW_PATCH="$patch" EXOFLOW_TARGET_BYTES=$(stat -c %s "$next")
cat >"$work/Release.java" <<JAVA
package org.exocore.exoflowpatch;
final class Release {
    static final String BASE_PACKAGE = "$base_package";
    static final int BASE = $build;
    static final String VERSION = "$version";
    static final String BEFORE = "$(sha256sum "$base" | cut -d' ' -f1)";
    static final String AFTER = "$(sha256sum "$next" | cut -d' ' -f1)";
}
JAVA
flags=(--edition 2024 --crate-type cdylib -C opt-level=s -C panic=abort -C strip=symbols)
rustc patch.rs "${flags[@]}" -o "$work/host.so"
python3 - "$work" "$base" "$next" <<'PY'
from pathlib import Path
import ctypes, sys, filecmp
work, base, target = map(Path, sys.argv[1:])
rebuild = ctypes.CDLL(str(work/'host.so')).Java_org_exocore_exoflowpatch_Patch_rebuild
rebuild.restype = ctypes.c_ubyte
with base.open('rb') as src, (work/'result.apk').open('wb') as out:
    if rebuild(None, None, src.fileno(), out.fileno()) != 1:
        sys.exit('Patch failed')
if not filecmp.cmp(work/'result.apk',target,shallow=False):
    sys.exit('Reconstruction mismatch')
print('Verified byte-identical APK reconstruction')
PY
rustc patch.rs "${flags[@]}" --target aarch64-linux-android -C linker="$cc" \
    -C link-arg=-Wl,-z,max-page-size=16384 -o "$work/lib/arm64-v8a/libpatch.so"
javac -source 8 -target 8 -Xlint:-options -encoding UTF-8 -bootclasspath "$bt/core-lambda-stubs.jar:$platform" \
    -d "$work/classes" Patch.java "$work/Release.java"
jar cf "$work/patch.jar" -C "$work/classes" .
d8 --min-api 28 --lib "$platform" --output "$work" "$work/patch.jar"
aapt2 link -I "$platform" --manifest AndroidManifest.xml --version-code "$code" --version-name "$version" -o "$work/helper.apk"
(cd "$work"; zip -q helper.apk classes.dex lib/arm64-v8a/libpatch.so)
zipalign -P 16 -f 4 "$work/helper.apk" "$work/aligned.apk"
apksigner sign --ks "$EXOFLOW_ANDROID_KEYSTORE" --ks-key-alias "$EXOFLOW_ANDROID_ALIAS" \
    --ks-pass env:EXOFLOW_ANDROID_STORE_PASS --key-pass env:EXOFLOW_ANDROID_KEY_PASS \
    --v4-signing-enabled false --out "$work/signed.apk" "$work/aligned.apk"
check_cert "$work/signed.apk"
zipalign -c -P 16 4 "$work/signed.apk"
mv "$work/signed.apk" "$dest"
