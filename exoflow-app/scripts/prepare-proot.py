#!/usr/bin/env python3
"""Pin Android PRoot inputs and collect distributable source/notice material.

Runs on the Linux build machine only. Package scripts are never executed.
"""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import zipfile

APT = "https://packages.termux.dev/apt/termux-main/pool/main/"
REV = "43ab79fa444ea287132136a589d53047f0e70b3a"
RECIPES = f"https://raw.githubusercontent.com/termux/termux-packages/{REV}/packages/"
PACKAGES = [
    ("p/proot/proot_5.1.107.107_aarch64.deb",
     "5436ecca1fa271ec1dfb8e48dd5df9bd2a6eba4e29c7f5066a07bddc7906beb3"),
    ("libt/libtalloc/libtalloc_2.6.0_aarch64.deb",
     "9e1a28ccd53d96cf3f45ee51275f006f642cada4ee551dc38a1a96d4978d753d"),
    ("liba/libandroid-shmem/libandroid-shmem_0.7_aarch64.deb",
     "0da3a24d558b93c92bcf8d611e0826a99ff96e396b148e6cdf33b47c47c57ff6"),
]
SOURCES = [
    ("proot-v5.1.107.107.zip",
     "https://github.com/termux/proot/archive/v5.1.107.107.zip",
     "a5281b98fc3780547bcc41aae3e620cff4be81126e1a11d1dab286b225e01ee0"),
    ("talloc-2.6.0.tar.gz",
     "https://www.samba.org/ftp/talloc/talloc-2.6.0.tar.gz",
     "26e4cfaaf37ef924b453079fcc08ef5deb612caf6579b11fe29ebedd6f60d93d"),
    ("libandroid-shmem-0.7.tar.gz",
     "https://github.com/termux/libandroid-shmem/archive/refs/tags/v0.7.tar.gz",
     "1e5ff8459bc0a8c229dd8a94b27d119987e09ef3414331c2b5ebfff20b98e867"),
    ("recipes/proot-build.sh", RECIPES + "proot/build.sh",
     "d7b563d59135c5acac066e9763339ea45fd6ff7a4adc5cae259c9fcb50920517"),
    ("recipes/proot-termux-chroot", RECIPES + "proot/termux-chroot",
     "71f5d77e680a029d0c053699b407bd4a45068153f1ec545eb1cd00b26dd36008"),
    ("recipes/libtalloc-build.sh", RECIPES + "libtalloc/build.sh",
     "1b704946a12cce342761d8ac18331ea78e244c6f5f263351ce4ca3c6ebb5b507"),
    ("recipes/libandroid-shmem-build.sh", RECIPES + "libandroid-shmem/build.sh",
     "301bfad6e00183251a0709fbe220a50389092936bd172cc12623ae1e10ce792f"),
]
LIBS = {
    "bin/proot": ("libproot.so", "00f316a50440d2bcb51fabca6b1bae4f641515d9214bf9ab4e046c6458b35832"),
    "libexec/proot/loader": ("libproot_loader.so", "ef18c93524913172a5858f62945233c31a63e729ff21635a797a2703dba003a2"),
    "lib/libtalloc.so.2.6.0": ("libtalloc.so", "8d3d6cbabc95a10e909c18ca8e084671a923cdfa7257e904e37a19aac0bbf1fa"),
    "lib/libandroid-shmem.so": ("libandroid-shmem.so", "2ec1856bf6430dd5c65e5a6f274dcc1dc6338ab6539fce1154a02ba97c60d646"),
}
NOTICE = '''ExoFlow Agent - optional Ubuntu runtime for Android
PRoot runs in a separate child process. The GUI does not link these components.

PRoot 5.1.107.107 and its loader
Copyright STMicroelectronics and contributors. GPL-2.0-or-later.
https://github.com/termux/proot/archive/v5.1.107.107.zip
License and attribution in proot.txt.

libtalloc 2.6.0
Copyright Andrew Tridgell, Stefan Metzmacher and contributors. LGPL-3.0-or-later.
https://www.samba.org/ftp/talloc/talloc-2.6.0.tar.gz
See libtalloc.txt and GPL-3.txt.

libandroid-shmem 0.7
Copyright Sergii Pylypenko and Fredrik Fornwall. BSD-3-Clause.
https://github.com/termux/libandroid-shmem/archive/refs/tags/v0.7.tar.gz
See libandroid-shmem.txt for terms and disclaimers.

Compiled Android packages by the Termux project.
https://github.com/termux/termux-packages/tree/43ab79fa444ea287132136a589d53047f0e70b3a/packages
Exocore packaging changes (2026-12-31)
Android library filenames, executable names, dynamic library paths ($ORIGIN),
and libtalloc.so SONAME/NEEDED spelling for the APK. See prepare-proot.py
and docs/new/PROOT_SOURCES.md in the build source.
'''


def verify(data, digest, name):
    if hashlib.sha256(data).hexdigest() != digest:
        raise SystemExit(f"SHA-256 mismatch: {name}")


def write(path, data, mode=0o644):
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as output:
        output.write(data)
        os.fchmod(output.fileno(), mode)
    os.replace(output.name, path)


def fetch(path, url, sha, offline):
    if path.exists():
        if not path.is_file() or path.is_symlink() or path.stat().st_size > 4 * 1024**2:
            raise SystemExit(f"Invalid cached artifact: {path}")
        verify(path.read_bytes(), sha, path)
    elif offline:
        raise SystemExit(f"Missing offline artifact: {path}")
    else:
        data = subprocess.check_output([
            "curl", "-q", "-fsSL", "--proto", "=https", "--proto-redir", "=https",
            "--max-time", "90", "--retry", "2", "--max-filesize", "4194304", url,
        ])
        verify(data, sha, url)
        write(path, data)
    return path


PINS = Path(__file__).with_name("proot-abis.json")


def prepare_libraries(root, offline, abi):
    packages, libs = PACKAGES, LIBS
    if abi != 'arm64-v8a':
        pins = json.loads(PINS.read_text())[abi]
        packages = pins["packages"].items()
        libs = {k: (v[0], pins["libs"][k]) for k, v in LIBS.items()}
    result = {}
    for pkg, sha in packages:
        path = fetch(root / "pool/main" / pkg, APT + pkg, sha, offline)
        payload = subprocess.check_output(["dpkg-deb", "--fsys-tarfile", path])
        with tarfile.open(fileobj=io.BytesIO(payload), mode="r:") as tar:
            for member in tar:
                src = member.name.removeprefix("./data/data/com.termux/files/usr/")
                if src not in libs or not member.isfile():
                    continue
                name, expected = libs[src]
                data = tar.extractfile(member).read()
                # Same-width ELF string table edits preserve all offsets and
                # LOAD alignment. Final expected digest pins each exact output.
                for old, new in ((b"/data/data/com.termux/files/usr/lib\0", b"$ORIGIN"),
                                 (b"libtalloc.so.2\0", b"libtalloc.so")):
                    data = data.replace(old, new.ljust(len(old), b"\0"))
                verify(data, expected, name)
                result[name] = data
    if set(result) != {name for name, _ in LIBS.values()}:
        raise SystemExit("Incomplete Android runtime")
    return result


def prepare_sources(root, offline):
    source = root / "source"
    files = [fetch(source / name, url, digest, offline) for name, url, digest in SOURCES]
    licenses = {"NOTICE.txt": NOTICE.encode()}
    with zipfile.ZipFile(files[0]) as z:
        licenses["proot.txt"] = z.read("proot-5.1.107.107/COPYING")
    with tarfile.open(files[1]) as tar:
        licenses["libtalloc.txt"] = tar.extractfile("talloc-2.6.0/LICENSE").read()
    with tarfile.open(files[2]) as tar:
        licenses["libandroid-shmem.txt"] = tar.extractfile("libandroid-shmem-0.7/LICENSE").read()
    gpl3 = Path("/usr/share/common-licenses/GPL-3").read_bytes()
    verify(gpl3, "3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986", "GPL-3")
    licenses["GPL-3.txt"] = gpl3
    for name, data in licenses.items():
        write(root / "license" / name, data)
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as z:
        for path in files:
            z.writestr(zipfile.ZipInfo(path.relative_to(source).as_posix()), path.read_bytes())
        for name, data in licenses.items():
            z.writestr(zipfile.ZipInfo("license/" + name), data)
        z.writestr(zipfile.ZipInfo(PINS.name), PINS.read_bytes())
        z.writestr(zipfile.ZipInfo("prepare-proot.py"), Path(__file__).read_bytes())
    write(root / "ExoFlow-proot-sources.zip", out.getvalue())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path,
                        default=Path.home() / ".cache/exoflow-native/apk-proot")
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--abi", default="arm64-v8a", choices=["arm64-v8a","armeabi-v7a","x86_64","x86"])
    args = parser.parse_args()
    root = args.output.absolute()
    root.mkdir(mode=0o700, exist_ok=True, parents=True)
    binaries = prepare_libraries(root, args.offline, args.abi)
    prepare_sources(root, args.offline)
    for name, data in binaries.items():
        target = root / ("lib" if args.abi == "arm64-v8a" else "lib-" + args.abi) / name
        write(target, data, 0o755)
        print(hashlib.sha256(data).hexdigest(), target)


if __name__ == "__main__":
    main()
