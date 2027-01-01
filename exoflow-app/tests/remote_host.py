"""Private PTY fixture for devices::tests::pair_to_real_host. Run via cargo test."""
import base64
import fcntl
import json
import os
from pathlib import Path
import pty
import re
import select
import socket
import struct
import subprocess
import sys
import tempfile
import termios
import time


def run(home):
    root = home / "exocore/exoflow"
    root.mkdir(parents=True)
    (root / "username.json").write_text(json.dumps({"username": "Tester"}))
    (root / "settings.json").write_text(json.dumps({"disabledMcp": ["exomotion"]}))
    env = dict(HOME=str(home), PATH=os.environ["PATH"], TERM="xterm-256color")
    script = Path(__file__).resolve().parents[2] / "exoflow-tui/scripts/remote-identity.sh"
    subprocess.run([script], env=env, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 110, 0, 0))
    host = subprocess.Popen([sys.argv[1]], cwd=home, env=env, start_new_session=True,
                            stdin=slave, stdout=slave, stderr=slave)
    buffer = bytearray()

    def wait(check):
        end = time.monotonic() + 12
        while host.poll() is None and time.monotonic() < end:
            if select.select([master], [], [], .06)[0]:
                buffer.extend(os.read(master, 65536))
            result = check()
            if result:
                return result
        raise RuntimeError("Timed out waiting for the test host")

    try:
        wait(lambda: b"ExoFlow" in buffer)
        os.write(master, f"/remote on 127.0.0.1:{port}\r".encode())
        registry = root / "remote/devices.json"
        wait(registry.is_file)
        os.write(master, b"/remote pair phone\r")
        match = wait(lambda: re.search(rb"\x1b\]52;c;([a-zA-Z0-9+=/]+)\x07", buffer))
        pair = dict(origin=f"https://127.0.0.1:{port}",
                    token=base64.b64decode(match.group(1)).decode(),
                    ca=(root / "remote/host.pem").read_text())
        # Credentials travel through a private pipe to the test process only.
        print(json.dumps(pair), flush=True)
        if sys.stdin.readline().strip() == "revoke":
            wait(lambda: b"proposed" in buffer)
            os.write(master, b"/remote revoke phone\r")
            wait(lambda: not json.loads(registry.read_text())["devices"])
            print("revoked", flush=True)
            sys.stdin.readline()
    finally:
        host.terminate()
        try:
            host.wait(timeout=3)
        except subprocess.TimeoutExpired:
            host.kill()
            host.wait()
        os.close(master)
        os.close(slave)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        run(Path(tmp))
