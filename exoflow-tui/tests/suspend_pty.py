"""Linux job control and terminal cleanup. Run suspend_pty.py <exoflow binary>."""
import fcntl
import json
import os
from pathlib import Path
import pty
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time

MOUSE_ON = b"\x1b[?1006h"
MOUSE_OFF = b"\x1b[?1006l"
SCREEN_ON = b"\x1b[?1049h"
SCREEN_OFF = b"\x1b[?1049l"


def controlling_terminal():
    # The child already started a new session. Assign its slave as the
    # controlling terminal so Unix job control checks the foreground group.
    fcntl.ioctl(0, termios.TIOCSCTTY, 0)


def run(binary, root, first):
    master, slave = pty.openpty()
    original = termios.tcgetattr(slave)

    def resize(cols, rows):
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))

    resize(100, 32)
    env = dict(HOME=str(root), PATH=os.environ["PATH"], TERM="xterm-256color",
               COLORTERM="truecolor")
    proc = subprocess.Popen([binary], cwd=root, env=env, stdin=slave, stdout=slave,
                            stderr=slave, start_new_session=True, preexec_fn=controlling_terminal)

    def read_until(*markers):
        output = bytearray()
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            if select.select([master], [], [], 0.05)[0]:
                output.extend(os.read(master, 65536))
            elif all(marker in output for marker in markers):
                return output
        raise AssertionError((markers, output[-400:]))

    def restored():
        read_until(MOUSE_OFF, SCREEN_OFF, b"\x1b[?2004l", b"\x1b[?1004l", b"\x1b[?25h")
        assert termios.tcgetattr(slave) == original, "shell termios was not restored"

    def active(with_mouse, *markers):
        out = read_until(SCREEN_ON, b"ExoFlow", b"\x1b[?2004h", b"\x1b[?1004h", *markers)
        assert (MOUSE_ON in out) == with_mouse, ("unexpected SGR mode", with_mouse)
        assert not termios.tcgetattr(slave)[3] & (termios.ICANON | termios.ECHO)

    def pause(with_mouse):
        if with_mouse:
            proc.send_signal(signal.SIGTSTP)
        else:
            os.write(master, b"\x1a")  # Ctrl+Z
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            pid, status = os.waitpid(proc.pid, os.WNOHANG | os.WUNTRACED)
            if pid:
                assert os.WIFSTOPPED(status), status
                break
            time.sleep(0.01)
        else:
            raise AssertionError("process did not suspend")
        restored()
        if with_mouse:
            resize(60, 25)
        proc.send_signal(signal.SIGCONT)
        active(with_mouse, b"draft")

    try:
        active(first)
        if first:
            os.write(master, b"\x1b[200~draft\x1b[201~")
            read_until(b"draft")
            pause(True)
            os.write(master, b"\x15/settings tools.mouse_interaction false\r")
            read_until(MOUSE_OFF)
            os.write(master, b"\x1b[200~draft\x1b[201~")
            read_until(b"draft")
            pause(False)
            proc.send_signal(signal.SIGTERM)
        else:
            # Respect the saved preference on the first frame of a restart.
            os.write(master, b"/quit\r")
        assert proc.wait(timeout=5) == 0
        restored()
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
        os.close(slave)


if __name__ == "__main__":
    exe = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        data = root / "exocore/exoflow"
        data.mkdir(parents=True, mode=0o700)
        (data / "username.json").write_text('{"username":"Alex"}')
        (data / "settings.json").write_text(json.dumps({
            "disabledMcp": ["exomotion"],
            "mcpServers": {"exomotion": {"builtin": True, "startup": "off"}},
        }))
        run(exe, root, first=True)
        run(exe, root, first=False)
    print("PASS Linux PTY suspend/resume, draft, resize, mouse preference, SIGTERM and /quit")
