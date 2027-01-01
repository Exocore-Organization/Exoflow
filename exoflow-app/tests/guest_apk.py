#!/usr/bin/env python3
"""Run the local build's packaged Ubuntu executables under Linux user-mode QEMU.

Run packaging/android/check.sh on the same APK first. This does not emulate
Android, JNI, or its kernel policy. Never run this with an untrusted APK.
"""
import hashlib
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tempfile
import zipfile

root = Path(__file__).resolve().parents[2]
apk = Path(os.environ.get('EXOFLOW_TEST_APK', root / 'target/dist/ExoFlow-app-android-arm64-v8a-debug.apk'))
if sys.argv[1:] not in ([], ['--live-read']):
    sys.exit('Optional --live-read sends a disposable file task to the configured test provider')
qemu = shutil.which('qemu-aarch64')
if not qemu:
    sys.exit('Install qemu-user or add qemu-aarch64 to PATH')
with tempfile.TemporaryDirectory() as temp, zipfile.ZipFile(apk) as package:
    base = Path(temp)
    entries = {f['path']: f for f in json.loads(package.read('assets/ubuntu/manifest.json'))['files']}
    for name in ['usr/bin/bash', 'usr/bin/env', 'home/exoflow/.local/bin/exoflow-tui'] + [
        'usr/lib/aarch64-linux-gnu/' + n for n in
        ['ld-linux-aarch64.so.1', 'libc.so.6', 'libm.so.6', 'libgcc_s.so.1', 'libtinfo.so.6']
    ]:
        item = entries[name]
        if 'link' in item:
            item = entries[str(Path(name).parent / item['link'])]
        data = package.read('lib/arm64-v8a/' + item['lib'])
        if data[:4] != b'\x7fELF' or hashlib.sha256(data).hexdigest() != item['sha256']:
            sys.exit('Invalid guest binary ' + name)
        out = base / Path(name).name
        out.write_bytes(data)
        out.chmod(0o700)
    run = [qemu, str(base/'ld-linux-aarch64.so.1'), '--library-path', temp]
    subprocess.run([*run, base/'env', '--version'], check=True, timeout=15)
    subprocess.run([*run, base/'bash', '--noprofile', '--norc', '-c',
                    'printf "Ubuntu Bash %s\\n" "$BASH_VERSION"'], check=True, timeout=15)
    wrapper = base / 'tui'
    env = dict(os.environ, EXOFLOW_TEST_TUI=str(wrapper))
    env.pop('EXOFLOW_TEST_LIVE_READ', None)
    setup = ''
        env['EXOFLOW_TEST_LIVE_READ'] = '1'
        certs = base/'ca-certificates.crt'
        certs.write_bytes(package.read('assets/' + entries['etc/ssl/certs/ca-certificates.crt']['asset']))
        setup += 'export SSL_CERT_FILE=' + shlex.quote(str(certs)) + '\n'
    wrapper.write_text('#!/bin/sh\n' + setup + 'exec ' + shlex.join([*run, str(base/'exoflow-tui')]) + ' "$@"\n')
    wrapper.chmod(0o700)
    subprocess.run(['cargo','test','--locked','--manifest-path',str(root/'exoflow-link/Cargo.toml'),
                    '--test','runtime','--','--ignored'], check=True,
                   env=env)
