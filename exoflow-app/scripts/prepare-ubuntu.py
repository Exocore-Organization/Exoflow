#!/usr/bin/env python3
"""Turn a pinned Ubuntu Base archive and matching TUI into signed-APK inputs."""
import argparse
import hashlib
import io
import json
import re
import shutil
import subprocess
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
BASE = ("https://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release/ubuntu-base-24.04.5-base-arm64.tar.gz",
        "a91d5a93010193712d346d761372b7c9db6dfcf093893161c64ca107f05914f2")
CA = ("https://ports.ubuntu.com/ubuntu-ports/pool/main/c/ca-certificates/ca-certificates_20240203_all.deb",
      "641de77d8f142cfd62a1a6f964ba67b20754d3337c480efb529d086075a06c9a")


def fetch(cache, spec, offline):
    url, digest = spec
    cache.mkdir(parents=True, exist_ok=True)
    target = cache / url.split('/')[-1]
    if not target.exists() and not offline:
        with tempfile.NamedTemporaryFile(dir=cache) as tmp:
            subprocess.run(['curl', '-fsSL', '--proto', '=https', '--retry', '3',
                            '-o', tmp.name, url], check=True)
            if hashlib.sha256(tmp.read()).hexdigest() != digest:
                raise ValueError(f'Download integrity failure for {url}')
            shutil.copyfile(tmp.name, target)
    if hashlib.sha256(target.read_bytes()).hexdigest() != digest:
        raise ValueError(f'Cache integrity failure for {target}')
    return target


IMAGES = {
    "arm64-v8a": BASE,
    "armeabi-v7a": (BASE[0].replace("arm64", "armhf"), "4fcee4d278f1c5232e085a021a85e4c6cef3853557a88d98ff380b5e5d5841bb"),
    "x86_64": (BASE[0].replace("arm64", "amd64"), "e77b6f10c2590cef872b33ee9f635a0e3fd1f57fb074c0e52b5c7f56147a0c86"),
}


def archives(cache, args):
    if args.abi != "x86":
        with tarfile.open(fetch(cache, IMAGES[args.abi], args.offline), "r:gz") as archive:
            yield archive
        return
    # Noble has i386 packages but no i386 Ubuntu Base tarball. Read package
    # contents only. Never execute maintainer scripts or extract links here.
    pins = json.loads(Path(__file__).with_name("ubuntu-i386.json").read_text())
    for part, digest in pins.values():
        spec = ("https://archive.ubuntu.com/ubuntu/" + part, digest)
        pkg = fetch(cache, spec, args.offline)
        raw = subprocess.check_output(["dpkg-deb", "--fsys-tarfile", pkg])
        with tarfile.open(fileobj=io.BytesIO(raw)) as archive:
            yield archive


def build(args, dest):
    cache = args.cache / 'proot-qa'
    elf_class, machine = {"arm64-v8a": (2, 183), "armeabi-v7a": (1, 40),
                          "x86_64": (2, 62), "x86": (1, 3)}[args.abi]
    deb = fetch(cache, CA, args.offline)
    for part in ['lib', 'license']:
        source = part if part != "lib" or args.abi == "arm64-v8a" else "lib-" + args.abi
        shutil.copytree(args.cache / 'apk-proot' / source, dest / part)
    assets = dest / 'assets'
    (assets / 'ubuntu/data').mkdir(parents=True)
    dirs, files = set(), {}

    def add(path, data, name=None):
        entry = {'path': path, 'size': len(data), 'sha256': hashlib.sha256(data).hexdigest()}
        if name or data.startswith(b'\x7fELF'):
            if not data.startswith(b'\x7fELF' + bytes([elf_class, 1])) or data[18:20] != bytes([machine, 0]):
                raise ValueError(f'Not {args.abi} ELF: {path}')
            entry['lib'] = name or f'libguest_{len(files):05d}.so'
            target = dest / 'lib' / entry['lib']
        else:
            entry['asset'] = f'ubuntu/data/{len(files):05d}'
            target = assets / entry['asset']
        with target.open('xb') as out:
            out.write(data)
        files[path] = entry

    for archive in archives(cache, args):
        for item in archive:
            path = item.name.removeprefix('./')
            if path in ('', '.', 'etc/resolv.conf', 'etc/hosts', 'etc/hostname',
                        'etc/ssl/certs/ca-certificates.crt') or path.startswith(('dev/', 'proc/')):
                continue
            if path in dirs and item.isdir() and args.abi == 'x86':
                continue
            if (path in dirs or path in files or '\\' in path or
                    any(p in ('', '.', '..') for p in path.split('/'))):
                raise ValueError(f'Unsafe or duplicate path {path}')
            if item.isdir():
                dirs.add(path)
            elif item.issym() or item.islnk():
                link = item.linkname if item.issym() else '/' + item.linkname.removeprefix('./')
                files[path] = {'path': path, 'link': link}
            elif item.isfile():
                add(path, archive.extractfile(item).read())
            else:
                raise ValueError(f'Unsupported entry {path}')
    if args.abi == "x86":
        for link, target in {"bin":"usr/bin", "lib":"usr/lib", "sbin":"usr/sbin",
                             "usr/bin/sh":"dash", "etc/os-release":"../usr/lib/os-release"}.items():
            if link not in dirs:
                files.setdefault(link, {"path":link, "link":target})
        dirs.update(["tmp", "var/tmp", "run", "etc/ssl/certs", "usr/local/bin"])
        if 'etc/passwd' not in files:
            add('etc/passwd', b'root:x:0:0:root:/root:/bin/bash\n')
    add('etc/hosts', b'127.0.0.1 localhost exoflow\n::1 localhost\n')
    add('etc/hostname', b'exoflow\n')
    package = subprocess.check_output(['dpkg-deb', '--fsys-tarfile', deb])
    with tarfile.open(fileobj=io.BytesIO(package)) as archive:
        certs = []
        for item in archive:
            path = item.name.removeprefix('./')
            if path.startswith('usr/share/ca-certificates/mozilla/') and path.endswith('.crt'):
                certs.append(archive.extractfile(item).read().strip())
            if path == 'usr/share/doc/ca-certificates/copyright':
                (dest / 'license/ca-certificates.txt').write_bytes(archive.extractfile(item).read())
        if not certs:
            raise ValueError('Missing Ubuntu trust store')
        add('etc/ssl/certs/ca-certificates.crt', b'\n'.join(certs) + b'\n')
    add('home/exoflow/.local/bin/exoflow-tui', args.tui.read_bytes(), 'libubuntu_tui.so')
    manifest = {'schema': 1, 'version': '24.04.5', 'dirs': sorted(dirs),
                'files': list(files.values())}
    (assets / 'ubuntu/manifest.json').write_text(json.dumps(manifest, separators=(',', ':')))
    print(f'{len(files)} Ubuntu entries, {len(certs)} roots, {len(list((dest/"lib").glob("*.so")))} installed ELF files')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--cache', type=Path, default=Path.home()/'.cache/exoflow-native')
    parser.add_argument('--tui', type=Path, default=ROOT/'target/arm64-ubuntu/aarch64-unknown-linux-gnu/release/exoflow-tui')
    parser.add_argument('--output', type=Path, default=ROOT/'target/guest')
    parser.add_argument('--offline', action='store_true')
    parser.add_argument('--abi', choices=[*IMAGES, 'x86'], default='arm64-v8a')
    args = parser.parse_args()
    out = args.output
    out.parent.mkdir(parents=True, exist_ok=True)
    if out.is_symlink() or (out.exists() and not (out/'.exoflow-guest').is_file()):
        raise SystemExit('Refusing to replace an unrecognized output directory')
    with tempfile.TemporaryDirectory(dir=out.parent) as tmp:
        stage = Path(tmp)/'guest'
        build(args, stage)
        (stage/'.exoflow-guest').touch()
        if out.exists():
            out.rename(Path(tmp)/'old')
        stage.rename(out)
