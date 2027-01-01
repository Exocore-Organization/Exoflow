"""Offline Linux terminal stress check. Use stress_pty.py <binary> [cycles]."""
import fcntl
import json
import os
from pathlib import Path
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time


def visible(data):
    # A partial redraw can use cursor moves for spaces between words.
    return re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]|\s", b"", data)


def run(binary, cycles):
    if cycles < 1:
        raise ValueError("cycles must be positive")
    with tempfile.TemporaryDirectory() as directory:
        data = Path(directory) / "exocore/exoflow"
        data.mkdir(parents=True, mode=0o700)
        (data / "username.json").write_text('{"username":"Alex"}')
        (data / "settings.json").write_text(json.dumps({
            "disabledMcp": ["exomotion"],
            "mcpServers": {"exomotion": {"builtin": True, "startup": "off"}},
        }))
        master, slave = pty.openpty()

        def size(cols, rows):
            fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))

        size(100, 32)
        env = dict(HOME=directory, TERM="xterm-256color", COLORTERM="truecolor",
                   PATH=os.environ["PATH"])
        proc = subprocess.Popen([binary], start_new_session=True, stdin=slave, stdout=slave, stderr=slave,
                                cwd=directory, env=env)
        status = Path(f"/proc/{proc.pid}/status")

        def kib(key):
            return int(status.read_text().split(key + ":")[1].split()[0])

        def output(keys=b"", contains=b""):
            if keys:
                os.write(master, keys)
            deadline = time.monotonic() + 3
            response = bytearray()
            while time.monotonic() < deadline:
                if select.select([master], [], [], 0.003)[0]:
                    response.extend(os.read(master, 65536))
                elif proc.poll() is not None:
                    break
                elif response and contains in visible(response):
                    return
            excerpt = visible(response).decode(errors="replace")[:320]
            raise RuntimeError((proc.poll(), keys[:16], contains, excerpt))

        def resize(cols, rows, move_left):
            # Trigger active redraw even on PTYs which lose SIGWINCH. Idle
            # resizing without a key is covered by productivity_pty.py.
            size(cols, rows)
            os.kill(proc.pid, signal.SIGWINCH)
            marker = b"Pasted" if cols == 100 else b""
            output(b"\x1b[D" if move_left else b"\x1b[C", marker)

        paste = b"\x1b[200~" + ("e\u0301 🦊 漢字\n" * 256).encode() + b"\x1b[201~"
        sizes = [(38, 30), (16, 6), (1, 1), (80, 24), (160, 48), (100, 32)]
        try:
            output(contains=b"ExoFlow")
            before = kib("VmRSS")
            warm = None
            started = time.monotonic()
            for i in range(cycles):
                output(paste, b"Pasted")
                for j, (width, height) in enumerate(sizes):
                    resize(width, height, j % 2 == 0)
                output(b"\x15")
                output(b"/access\r", b"Readonly")
                output(b"\x03")
                if i == 9:
                    warm = kib("VmRSS")
            output(b"/health\r", b"Memory")
            result = dict(cycles=cycles, resizes=cycles * len(sizes),
                          elapsed_s=round(time.monotonic() - started, 2),
                          initial_kib=before, after_ten_kib=warm,
                          final_kib=kib("VmRSS"), peak_kib=kib("VmHWM"))
            os.write(master, b"/quit\r")
            if proc.wait(timeout=4) != 0:
                raise RuntimeError("Unclean exit")
            print(json.dumps(result))
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
            os.close(master)
            os.close(slave)


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(), int(sys.argv[2]) if len(sys.argv) > 2 else 100)
