#!/usr/bin/env bash
# Standalone Rust client with an OS-installed Ubuntu runtime.
set -euo pipefail
cd "$(dirname "$0")/.."
case "${1:-arm64}" in
  arm64|arm64-v8a) arch=arm64-v8a; target=aarch64-linux-android; clang=aarch64-linux-android;;
  arm|armeabi-v7a) arch=armeabi-v7a; target=armv7-linux-androideabi; clang=armv7a-linux-androideabi;;
  x86) arch=x86; target=i686-linux-android; clang=i686-linux-android;;
  x86_64) arch=x86_64; target=x86_64-linux-android; clang=x86_64-linux-android;;
  *) echo 'Unsupported Android ABI'  >&2; exit 2;;
esac
mode=${2:-debug}
case "$mode" in
  debug) flags=();;
  release)
    : "${EXOFLOW_ANDROID_KEYSTORE:?Original private release keystore required}"
    : "${EXOFLOW_ANDROID_ALIAS:?Set signing alias}"
    : "${EXOFLOW_ANDROID_STORE_PASS:?Set keystore password in environment}"
    : "${EXOFLOW_ANDROID_KEY_PASS:?Set key password in environment}"
    : "${EXOFLOW_ANDROID_CERT_SHA256:?Set original signing certificate SHA-256 fingerprint}"
    flags=(--release);;
  *) echo 'Expected debug or release' >&2; exit 2;;
esac
step=${3:-build}
case "$step" in build|prepare|package) ;; *) echo 'Expected build, prepare or package' >&2; exit 2;; esac
if [[ $mode == release && $step == package ]]; then
    echo 'Release packaging requires a fresh Cargo build.' >&2; exit 2
fi
version=$(awk -F'"' '/^version = "/ {print $2; exit}' Cargo.toml)
manifest=packaging/android/AndroidManifest.xml
base_code=$(sed -n 's/.*android:versionCode="\([0-9]*\)".*/\1/p' "$manifest")
code=${EXOFLOW_ANDROID_VERSION_CODE:-$base_code}
if [[ ! $code =~ ^[1-9][0-9]{0,9}$ ]] || (( code < base_code || code > 2100000000 )); then
    echo "Android version code must be at least $base_code and at most 2100000000." >&2; exit 2
fi
if [[ $mode == release ]]; then
    grep -Fq "android:versionName=\"$version\"" "$manifest" || { echo "Manifest and app version mismatch" >&2; exit 2; }
    for crate in ../exoflow-tui ../exoflow-tui/crates/exoflow-updater; do
        grep -Fxq "version = \"$version\"" "$crate/Cargo.toml" || { echo "Version mismatch in $crate" >&2; exit 2; }
    done
    pin=$(<packaging/android/updates.pub)
    if [[ ! $pin =~ ^[0-9a-f]{64}$ || ${EXOFLOW_RELEASE_PUBLIC_KEY:-$pin} != "$pin" ]]; then
        echo "Invalid Android update verification key" >&2; exit 2
    fi
    export EXOFLOW_RELEASE_PUBLIC_KEY="$pin"
fi
sdk=${ANDROID_SDK_ROOT:-${ANDROID_HOME:-$HOME/Android/Sdk}}
ndk=${ANDROID_NDK_HOME:-$sdk/ndk/28.2.13676358}
llvm="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
bt="$sdk/build-tools/${ANDROID_BUILD_TOOLS:-35.0.0}"
jar="$sdk/platforms/android-36/android.jar"
export PATH="${JAVA_HOME:?Set JAVA_HOME to a JDK}/bin:$PATH"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/../target/android}
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-1}
vars=${target//-/_}
export "CC_$vars=$llvm/${clang}28-clang" "CXX_$vars=$llvm/${clang}28-clang++"
export "AR_$vars=$llvm/llvm-ar" "CARGO_TARGET_${vars^^}_LINKER=$llvm/${clang}28-clang"
for f in "$jar" "$bt/aapt2" "$bt/d8" "$llvm/${clang}28-clang" "$bt/zipalign" "$bt/apksigner" \
         "$bt/core-lambda-stubs.jar" "$llvm/llvm-strip" "$llvm/llvm-readelf" "$llvm/llvm-nm"; do
    test -f "$f" || { echo "Missing Android build dependency $f" >&2; exit 1; }
done
if [[ $arch != arm64-v8a ]]; then
    export "CARGO_TARGET_${vars^^}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384"
fi
if [[ $step == build ]]; then
    cargo rustc --locked -p exoflow-app --lib --crate-type cdylib --target "$target" "${flags[@]}"
fi
dist=${EXOFLOW_DIST_DIR:-$PWD/../target/dist}
mkdir -p "$CARGO_TARGET_DIR" "$dist"
work=$(mktemp -d "$CARGO_TARGET_DIR/assemble.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
mkdir "$work"/{classes,gen,dex}
cache=${XDG_CACHE_HOME:-$HOME/.cache}/exoflow/android
mkdir -p -m 700 "$cache"
id=org.exocore.exoflow
if [[ $mode == debug ]]; then id=$id.debug; fi
"$bt/aapt2" compile --no-crunch --dir packaging/android/res -o "$work/res.zip"
"$bt/aapt2" link -I "$jar" --manifest packaging/android/AndroidManifest.xml \
    --replace-version --version-name "$version" --version-code "$code" \
    --rename-manifest-package "$id" --java "$work/gen" -o "$work/base.apk" "$work/res.zip"
javac -source 8 -target 8 -Xlint:-options -encoding UTF-8 -bootclasspath "$bt/core-lambda-stubs.jar:$jar" \
    -d "$work/classes" packaging/android/*.java "$work"/gen/org/exocore/exoflow/R.java
jar cf "$work/bridge.jar" -C "$work/classes" .
"$bt/d8" --thread-count 1 --min-api 28 --lib "$jar" --output "$work/dex" "$work/bridge.jar"
if [[ $step == prepare ]]; then echo 'NativeActivity, foreground service and resources compiled'; exit; fi

lib="$CARGO_TARGET_DIR/$target/$mode/libexoflow_app.so"
"$llvm/llvm-strip" --strip-unneeded -o "$work/libexoflow_app.so" "$lib"
"$llvm/llvm-readelf" -W -l "$work/libexoflow_app.so" > "$work/headers"
"$llvm/llvm-nm" -D --defined-only "$work/libexoflow_app.so" > "$work/symbols"
guest=${EXOFLOW_GUEST_DIR:-$PWD/../target/guest}
python3 -B packaging/android/assemble.py "$work" "$guest" "$arch" "$mode"
"$bt/zipalign" -P 16 -f 4 "$work/base.apk" "$work/aligned.apk"
if [[ $mode == debug ]]; then
    export EXOFLOW_ANDROID_KEYSTORE="$cache/debug.jks" EXOFLOW_ANDROID_ALIAS=androiddebugkey
    export EXOFLOW_ANDROID_STORE_PASS=android EXOFLOW_ANDROID_KEY_PASS=android
    if [[ ! -f $EXOFLOW_ANDROID_KEYSTORE ]]; then
        (umask 077; keytool -genkeypair -alias androiddebugkey -keyalg RSA -keysize 3072 \
            -keystore "$EXOFLOW_ANDROID_KEYSTORE" -storepass:env EXOFLOW_ANDROID_STORE_PASS \
            -keypass:env EXOFLOW_ANDROID_KEY_PASS -dname 'CN=ExoFlow Local Debug' -validity 3650)
    fi
fi
"$bt/apksigner" sign --ks "$EXOFLOW_ANDROID_KEYSTORE" --ks-key-alias "$EXOFLOW_ANDROID_ALIAS" \
    --ks-pass env:EXOFLOW_ANDROID_STORE_PASS --key-pass env:EXOFLOW_ANDROID_KEY_PASS \
    --v4-signing-enabled false --out "$work/signed.apk" "$work/aligned.apk"
"$bt/apksigner" verify --verbose --print-certs "$work/signed.apk" >"$work/verification"
"$bt/zipalign" -c -P 16 4 "$work/signed.apk"
"$bt/aapt2" dump badging "$work/signed.apk" >"$work/badging"
grep -Fq "package: name='$id' versionCode='$code' versionName='$version'" "$work/badging"
grep -Fxq "native-code: '$arch'" "$work/badging"
grep -Fxq "minSdkVersion:'28'" "$work/badging"
grep -Fxq "targetSdkVersion:'36'" "$work/badging"
if [[ $mode == release ]]; then
    pin=${EXOFLOW_ANDROID_CERT_SHA256//:/}
    [[ ${pin,,} =~ ^[a-f0-9]{64}$ ]] && grep -Fxiq "Signer #1 certificate SHA-256 digest: $pin" "$work/verification" ||
        { echo 'Signing identity mismatch' >&2; exit 1; }
fi
out="$dist/ExoFlow-app-android-$arch-$mode.apk"
mv "$work/signed.apk" "$out"
(cd "$dist"; sha256sum "$(basename "$out")" | tee "$(basename "$out").sha256")
echo "Verified $out ($id)"
