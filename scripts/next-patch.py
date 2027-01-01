#!/usr/bin/env python3
"""Advance the stable app, TUI, updater and Android build together."""
import argparse
import re
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--apply", action="store_true", help="write the proposed versions")
args = parser.parse_args()
root = Path(__file__).resolve().parents[1]
changes = {}


def replace(path, pattern, old, new):
    body = changes.get(path, path.read_text())
    if re.findall(pattern, body, re.M) != [old]:
        raise SystemExit(f"Expected a single {old} version in {path}")
    changes[path] = re.sub(pattern, new, body, flags=re.M)


app, tui = root / "exoflow-app", root / "exoflow-tui"
updater = tui / "crates/exoflow-updater"
version = re.search(r'^version = "(\d+\.\d+\.\d+)"$', (app / "Cargo.toml").read_text(), re.M)
if not version:
    raise SystemExit("Expected a stable app version")
old = version[1]
prefix, patch = old.rsplit(".", 1)
new = f"{prefix}.{int(patch) + 1}"
for crate in (app, tui, updater):
    replace(crate / "Cargo.toml", r'(?<=^version = ")[^"]+(?="$)', old, new)
for crate in (app, tui):
    for name in (crate.name, updater.name):
        replace(crate / "Cargo.lock", rf'(?<=^name = "{name}"\nversion = ")[^"]+(?="$)', old, new)
manifest = app / "packaging/android/AndroidManifest.xml"
replace(manifest, r'(?<=android:versionName=")[^"]+', old, new)
code = re.search(r'android:versionCode="(\d+)"', changes[manifest])
if not code or int(code[1]) >= 2100000000:
    raise SystemExit("Invalid or exhausted Android version code")
next_code = str(int(code[1]) + 1)
replace(manifest, r'(?<=android:versionCode=")\d+', code[1], next_code)
print(f"v{old} → v{new}, Android {code[1]} → {next_code}")
if args.apply:
    for path, content in changes.items():
        path.write_text(content)
else:
    print("Preview only. Pass --apply once when preparing a new release.")
