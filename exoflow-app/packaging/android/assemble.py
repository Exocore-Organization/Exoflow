#!/usr/bin/env python3
"""Assemble the Android client and Ubuntu payload. Validate before signing."""
from pathlib import Path, PurePosixPath
import hashlib
import json
import re
import sys
import zipfile

work, guest = map(Path, sys.argv[1:3])
abi, mode = sys.argv[3:5]
machines = {"arm64-v8a": (2, 183), "armeabi-v7a": (1, 40), "x86": (1, 3), "x86_64": (2, 62)}
if abi not in machines:
    raise SystemExit('Unsupported architecture for the Ubuntu payload')
symbols = (work / 'symbols').read_text().split()
for name in ('ANativeActivity_onCreate', 'Java_org_exocore_exoflow_MainActivity_refreshRenderer', 'Java_org_exocore_exoflow_MainActivity_viewport',
             'Java_org_exocore_exoflow_MainActivity_serviceStatus',
             'Java_org_exocore_exoflow_AgentService_runEngine',
             'Java_org_exocore_exoflow_AgentService_resetCancellation',
             'Java_org_exocore_exoflow_AgentService_cancelWork'):
    if name not in symbols:
        raise SystemExit(f'Missing native entry point {name}')
segments = [line.split() for line in (work / 'headers').read_text().splitlines()
            if line.strip().startswith('LOAD ')]
if not segments or any(int(s[-1], 16) < 16384 for s in segments):
    raise SystemExit('Unsupported native library segment alignment')


def regular(file):
    if not file.is_file() or file.is_symlink():
        raise SystemExit(f'Missing or unsafe file {file}')
    return file


def relative(value):
    p = PurePosixPath(value)
    if not value or p.is_absolute() or '..' in p.parts or str(p) != value or '\\' in value:
        raise SystemExit('Invalid guest image path')
    return value


meta = regular(guest / 'assets/ubuntu/manifest.json')
manifest = json.loads(meta.read_bytes())
if manifest['schema'] != 1 or not manifest['version'].startswith('24.04'):
    raise SystemExit('Unsupported Ubuntu image')
libraries = {path.name: regular(path) for path in (guest / 'lib').glob('*.so')}
for name in ('libproot.so', 'libproot_loader.so'):
    if name not in libraries:
        raise SystemExit(f'Missing {name} from $EXOFLOW_GUEST_DIR/lib')
libraries['libexoflow_app.so'] = regular(work / 'libexoflow_app.so')
for name, path in libraries.items():
    if not re.fullmatch(r'lib[A-Za-z0-9_.+-]+\.so', name):
        raise SystemExit(f'Unsupported Android library name {name}')
    with path.open('rb') as stream:
        elf = stream.read(20)
    if elf[:6] != b'\x7fELF' + bytes([machines[abi][0], 1]) or elf[18:20] != bytes([machines[abi][1], 0]):
        raise SystemExit(f'Expected {abi} ELF in {name}')
assets = {'ubuntu/manifest.json': meta}
entries = {}
for directory in manifest['dirs']:
    relative(directory)
for entry in manifest['files']:
    name = relative(entry['path'])
    if mode != 'debug' and name.startswith('etc/exoflow/providers/'):
        raise SystemExit('Remove private provider configuration before release packaging')
    if name in entries or len(entry.keys() & {'lib','asset','link'}) != 1:
        raise SystemExit(f'Invalid manifest entry {name}')
    entries[name] = entry
    if 'link' in entry:
        continue
    if 'asset' in entry:
        asset = relative(entry['asset'])
        if not asset.startswith('ubuntu/data/'):
            raise SystemExit(f'Invalid Ubuntu asset {asset}')
        file = regular(guest / 'assets' / asset)
        assets[asset] = file
        if file.read_bytes().startswith(b'\x7fELF'):
            raise SystemExit(f'Executable must be an installed APK library: {name}')
    else:
        file = libraries[entry['lib']]
    if entry['size'] != file.stat().st_size or hashlib.sha256(file.read_bytes()).hexdigest() != entry['sha256']:
        raise SystemExit(f'Mismatched Ubuntu payload {name}')
for name in ('usr/bin/env','home/exoflow/.local/bin/exoflow-tui'):
    if 'lib' not in entries.get(name,{}):
        raise SystemExit(f'Missing executable {name}')
if 'etc/os-release' not in entries:
    raise SystemExit('Missing Ubuntu identity')
for folder in ('license', 'assets/license'):
    for file in (guest / folder).glob('*.txt'):
        assets['license/' + file.name] = regular(file)
with zipfile.ZipFile(work / 'base.apk','a') as apk:
    for name, path in sorted(libraries.items()):
        apk.writestr(zipfile.ZipInfo(f'lib/{abi}/{name}'), path.read_bytes(), zipfile.ZIP_DEFLATED)
    for name, path in sorted(assets.items()):
        apk.writestr(zipfile.ZipInfo('assets/' + name), path.read_bytes(), zipfile.ZIP_DEFLATED)
    apk.writestr(zipfile.ZipInfo('classes.dex'), (work/'dex/classes.dex').read_bytes(), zipfile.ZIP_DEFLATED)
print(f"Packaged {len(libraries)} OS-installed ELF files and {len(assets)} Ubuntu data assets")
