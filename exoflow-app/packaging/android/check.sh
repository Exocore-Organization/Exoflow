#!/usr/bin/env bash
# Host-side smoke tests. This never installs or publishes an APK.
set -euo pipefail
cd "$(dirname "$0")/../.."
sdk=${ANDROID_SDK_ROOT:-${ANDROID_HOME:-$HOME/Android/Sdk}}
bt="$sdk/build-tools/${ANDROID_BUILD_TOOLS:-35.0.0}"
export PATH="${JAVA_HOME:?Set JAVA_HOME to a JDK}/bin:$PATH"
apk=${1:-../target/dist/ExoFlow-app-android-arm64-v8a-debug.apk}
test -s "$apk"
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
"$bt/apksigner" verify --verbose --print-certs "$apk" > "$scratch/signature"
grep -E '^Verified using v[23] scheme .*: true$' "$scratch/signature"
"$bt/zipalign" -c -P 16 4 "$apk"
"$bt/aapt2" dump badging "$apk" > "$scratch/badging"
id=org.exocore.exoflow
if [[ $apk == *-debug.apk ]]; then id=$id.debug; fi
grep -F "package: name='$id'" "$scratch/badging"
"$bt/aapt2" dump xmltree --file AndroidManifest.xml "$apk" > "$scratch/manifest"
grep -E 'extractNativeLibs.*=true' "$scratch/manifest"
grep -F 'org.exocore.exoflow.AgentService' "$scratch/manifest"
grep -F ':ui' "$scratch/manifest"
grep -F ':engine' "$scratch/manifest"
if grep -Eiq 'com.termux|RUN_COMMAND' "$scratch/manifest"; then exit 1; fi
grep -F "launchable-activity: name='org.exocore.exoflow.MainActivity'" "$scratch/badging"
grep -Fx "minSdkVersion:'28'" "$scratch/badging"
grep -Fx "targetSdkVersion:'36'" "$scratch/badging"
abi=$(sed -n "s/^native-code: '\([^']*\)'$/\1/p" "$scratch/badging")
case "$abi" in arm64-v8a|armeabi-v7a|x86|x86_64) ;; *) exit 1;; esac
export CHECK_ABI=$abi
python3 - "$apk" "$scratch/changed.apk" <<'PY'
import os, pathlib, shutil, sys, zipfile
apk, changed = map(pathlib.Path, sys.argv[1:])
abi = os.environ["CHECK_ABI"]
with zipfile.ZipFile(apk) as pkg:
    if "res/mipmap-anydpi-v26/ic_launcher.xml" not in pkg.namelist():
        raise SystemExit("Missing Android adaptive launcher icon")
    icon = pathlib.Path("packaging/android/res/mipmap-xxxhdpi/ic_launcher.png")
    if pkg.read("res/mipmap-xxxhdpi-v4/ic_launcher.png") != icon.read_bytes():
        raise SystemExit("Unexpected Android launcher artwork")
    import json, hashlib
    libs = set(name for name in pkg.namelist() if name.startswith("lib/"))
    required = ("libexoflow_app.so", "libproot.so", "libproot_loader.so")
    for name in required:
        if f"lib/{abi}/{name}" not in libs:
            raise SystemExit(f"Missing {name}")
    native = pkg.getinfo(f"lib/{abi}/libexoflow_app.so")
    dex = pkg.read("classes.dex")
    for cls in (b'Lorg/exocore/exoflow/MainActivity;', b'Lorg/exocore/exoflow/AgentService;'):
        if cls not in dex:
            raise SystemExit(f'missing Android class {cls!r}')
    for prefix in (b'Lio/flutter/', b'Lkotlin/', b'Lorg/rustls/', b'com.termux'):
        if prefix in dex:
            raise SystemExit(f'unexpected bridge dependency {prefix!r}')
    image = json.loads(pkg.read("assets/ubuntu/manifest.json"))
    assert image["schema"] == 1 and image["version"].startswith("24.04")
    targets = set()
    for entry in image['files']:
        if "link" in entry:
            continue
        if "lib" in entry:
            file = f"lib/{abi}/" + entry['lib']
            targets.add(entry['path'])
        else:
            file = "assets/" + entry['asset']
        raw = pkg.read(file)
        if len(raw) != entry["size"] or hashlib.sha256(raw).hexdigest() != entry["sha256"]:
            raise SystemExit(f'Guest verification failed for {file}')
        if ("lib" in entry) != raw.startswith(b"\x7fELF"):
            raise SystemExit(f'Invalid executable placement {file}')
    if not {"usr/bin/env","home/exoflow/.local/bin/exoflow-tui"}.issubset(targets):
        raise SystemExit("Missing packaged Ubuntu launcher")
    print(f"Verified {len(targets)} Ubuntu ELF mappings and {len(image['files'])} image entries")
    bad = pkg.testzip()
    if bad is not None:
        raise SystemExit(f'ZIP verification failed for {bad!r}')
    # Corrupt a disposable copy. This must fail signature verification.
    shutil.copyfile(apk, changed)
    with changed.open('r+b') as out:
        out.seek(native.header_offset + native.file_size // 2)
        original = out.read(1)[0]
        out.seek(-1, 1)
        out.write(bytes([original ^ 1]))
PY
if "$bt/apksigner" verify "$scratch/changed.apk" >"$scratch/tampered" 2>&1; then
    echo 'Altered APK passed verification' >&2; exit 1
fi
grep -q 'DOES NOT VERIFY' "$scratch/tampered"
test_rejection() {
    expected=$1
    shift
    if "$@" >"$scratch/result" 2>&1; then
        echo "Expected rejection for $*" >&2; exit 1
    fi
    grep -Fq "$expected" "$scratch/result"
}
test_rejection 'Unsupported Android ABI' scripts/android.sh unsupported
test_rejection 'Original private release keystore required' env -u EXOFLOW_ANDROID_KEYSTORE scripts/android.sh arm64 release
test_rejection 'Android version code' env EXOFLOW_ANDROID_VERSION_CODE=0 scripts/android.sh arm64 debug
printf 'Verified package contents and signing. Rejected modified bytes, unknown ABI, missing release key and invalid version code.\n'
sha256sum "$apk"
