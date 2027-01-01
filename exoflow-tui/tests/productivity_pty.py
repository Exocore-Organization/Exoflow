"""Exercise tasks and preferences in a disposable Linux PTY, without a provider."""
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

exe = Path(sys.argv[1]).resolve()
down = b"\x1b[B"
interrupt = b"\x03"
esc = b"\x1b"


def text(data):
    # Ratatui jumps across unchanged blank cells with cursor positioning.
    return re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]|\s", b"", data)


def run(root, args, scenario):
    master, slave = pty.openpty()

    def resize(columns):
        size = struct.pack("HHHH", 30, columns, 0, 0)
        fcntl.ioctl(slave, termios.TIOCSWINSZ, size)

    resize(38)
    env = dict(HOME=str(root), PATH=os.environ["PATH"], TERM="xterm-256color",
               XDG_DATA_HOME=str(root / "data"), NO_COLOR="1")
    proc = subprocess.Popen([exe, *args], start_new_session=True, env=env, cwd=root,
                            stdin=slave, stdout=slave, stderr=slave)

    def step(keys=b"", expected=b""):
        if keys:
            os.write(master, keys)
        output = b""
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            if select.select([master], [], [], 0.08)[0]:
                output += os.read(master, 65536)
            elif output and text(expected) in text(output):
                return
            elif proc.poll() is not None:
                break
        raise AssertionError((keys, expected, text(output)[-480:]))

    def widen():
        resize(96)
        os.kill(proc.pid, signal.SIGWINCH)
        # On expansion the model moves to the far right of the footer.
        # It must repaint without extra keyboard or focus events.
        step(expected=b"DeepSeek - Free")

    try:
        step(expected=b"ExoFlow")
        scenario(step, widen)
        os.write(master, b"/quit\r")
        assert proc.wait(timeout=4) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
        os.close(slave)


def choose(step, keys, expected=b""):
    # The picker ignores Enter from the opening keystroke for 250 ms.
    time.sleep(0.30)
    step(keys + b"\r", expected)


def create(step, widen):
    step(b"/tasks add Read\r", b"0/1 tasks")
    step(b"/tasks add Test | after 1\r", b"0/2 tasks")
    step(b"/tasks start 2\r", b"Finish dependencies first")
    step(b"/tasks done 1\r", b"1/2 tasks")
    step(b"/tasks start 2\r")
    step(b"/tasks\r", b"Enter change status")
    step(interrupt)
    step(b"/rename Small screen\r", b"Small screen")
    step(b"/health\r", b"Memory")
    widen()
    step(b"/context\r", b"History")
    choose(step, down)
    # The diff renderer can reuse letters from /health on the title row.
    # Verify the slider itself, then verify the saved choice on disk.
    step(b"/effort\r", b"low medium high")
    choose(step, b"\x1b[C" * 2)
    step(b"/checkpoint\r", b"/restore")


def read(path):
    return json.loads(path.read_text())


with tempfile.TemporaryDirectory() as workspace:
    root = Path(workspace)
    data = root / "exocore/exoflow"
    data.mkdir(parents=True)
    (data / "username.json").write_text('{"username":"Ada"}')
    settings = data / "settings.json"
    settings.write_text(json.dumps(dict(disabledMcp=["exomotion"], mcpServers=dict(
        exomotion=dict(builtin=True, startup="off")))))

    run(root, ("--model", "deepseek-free"), create)
    session, = (data / "sessions").glob("*.json")
    checkpoint, = (data / "checkpoints").glob("*.json")
    saved = read(session)
    assert saved["messages"] == [] and saved["title"] == "Small screen"
    assert [task["state"] for task in saved["tasks"]] == ["Completed", "Active"]
    assert saved["tasks"][1]["after"] == [1]
    assert read(checkpoint)["tasks"] == saved["tasks"]
    assert read(settings)["contextLimit"] == "low"
    assert read(settings)["effort"]["deepseek-free"] == "high"

    def restore(step, widen):
        step(b"/tasks\r", b"Completed")
        choose(step, down, b"Choose status")
        choose(step, down * 4, b"2/2 tasks")
        step(b"/effort\r", b"Behavior profile \xc2\xb7 high")
        step(esc)
        widen()
        step(f"/restore {checkpoint.stem}\r".encode())
        step(b"/tasks\r", b"after [1]")
        step(interrupt)

    run(root, ("--convo", session.stem), restore)
    assert read(session)["tasks"][1]["state"] == "Completed"
    branch, = set((data / "sessions").glob("*.json")) - {session}
    assert read(branch)["tasks"] == saved["tasks"]
    assert read(branch)["id"] != saved["id"]
    print("PTY tasks, dependencies, checkpoint branch, Ctrl+C, resize, health, context and effort passed")
