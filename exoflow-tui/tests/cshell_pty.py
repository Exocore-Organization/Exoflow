"""Exercise agent-controlled /cshell through a Linux PTY and a loopback model.

Run python3 tests/cshell_pty.py target/release/exoflow. The test owns its
workspace and job. No real account or external network is required.
"""
import fcntl
from http.server import BaseHTTPRequestHandler, HTTPServer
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
import threading
import time

TOOL = "cshell-exocore"
# The last exec keeps the PID stable so we can verify actual termination.
COMMAND = "echo $$ > job.pid; cat marker; exec sleep 60"
SCRIPT = [
    dict(action="start", command=COMMAND),
    dict(action="list"),
    dict(action="output", id=1),
    "Inspection finished.",
    dict(action="stop", id=1),
    dict(action="list"),
    "Shutdown finished.",
    "Plan checked.",
    "Read only checked.",
]


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        turn = len(self.server.requests)
        self.server.requests.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
        if turn >= len(SCRIPT):
            return self.send_error(400, "Unexpected extra generation")
        if turn == 1:
            # Allow the process to start and its first output batch to reach the UI.
            deadline = time.monotonic() + 5
            while not self.server.pidfile.exists() and time.monotonic() < deadline:
                time.sleep(.02)
            time.sleep(.45)
        elif turn == 5:
            # The stop signal can be acknowledged before the child is reaped.
            deadline = time.monotonic() + 5
            while self.server.child.exists() and time.monotonic() < deadline:
                time.sleep(.02)
            time.sleep(.15)
        action = SCRIPT[turn]
        if isinstance(action, dict):
            call = dict(index=0, id=f"job-{turn}", type="function",
                        function=dict(name=TOOL, arguments=json.dumps(action)))
            delta, reason = dict(tool_calls=[call]), "tool_calls"
        else:
            delta, reason = dict(content=action), "stop"
        events = [dict(choices=[dict(delta=delta)]),
                  dict(choices=[dict(delta={}, finish_reason=reason)])]
        data = "".join("data: " + json.dumps(event) + "\n\n" for event in events)
        body = (data + "data: [DONE]\n\n").encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def trial(exe, root, server):
    work = root / "workspace"
    work.mkdir()
    marker = f"ready-{root.name}"
    (work / "marker").write_text(marker + "\n")
    server.pidfile = work / "job.pid"
    server.requests = []
    data = root / "exocore/exoflow"
    data.mkdir(parents=True)
    (data / "username.json").write_text('{"username":"Tester"}')
    (data / "settings.json").write_text(json.dumps(dict(
        accessMode="workspace", subagentEnabled=False, disabledMcp=["exomotion"])))
    profiles = root / "exocore/exFlow/providers.json"
    profiles.parent.mkdir(mode=0o700)
    profile = dict(name="local", model="test", protocol="chat", tools=True,
                   endpoint=f"http://127.0.0.1:{server.server_port}/v1/chat/completions")
    profiles.write_text(json.dumps([profile]))
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 36, 110, 0, 0))
    env = dict(HOME=str(root), TERM="xterm-256color", COLORTERM="truecolor", PATH=os.environ["PATH"])
    proc = subprocess.Popen([exe, "--model", "custom/local"], start_new_session=True,
                            stdin=slave, stdout=slave, stderr=slave, cwd=work, env=env)

    def history():
        file = next((data / "sessions").glob("*.json"), None)
        return json.loads(file.read_text())["messages"] if file else []

    def step(keys, *markers, answer=None):
        if keys:
            os.write(master, keys)
        buf = bytearray()
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline and proc.poll() is None:
            if select.select([master], [], [], .08)[0]:
                buf += os.read(master, 65536)
            visible = re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]|\s", b"", buf)
            if all(m in visible for m in markers):
                if answer is None or (history() and history()[-1]["content"] == answer):
                    return
        raise AssertionError((keys, markers, len(server.requests), buf[-450:]))

    def finish(index):
        answer = SCRIPT[index]
        step(b"y", answer.replace(" ", "").encode(), answer=answer)

    def result(index):
        call, reply = server.requests[index + 1]["messages"][-2:]
        assert call["tool_calls"][0]["function"]["name"] == TOOL
        assert reply["role"] == "tool" and reply["tool_call_id"] == f"job-{index}"
        return reply["content"]

    try:
        step(b"", b"ExoFlow")
        step(b"Start a background job, list jobs and inspect the output.\r", b"Allowthisaction?", b"sleep60")
        assert len(server.requests) == 1 and not server.pidfile.exists()
        # No further approval is supplied for list or output.
        finish(3)
        pid = int(server.pidfile.read_text())
        server.child = Path("/proc") / str(pid)
        assert (server.child / "cwd").resolve() == work
        assert re.search(r"\b1\b", result(0)), result(0)
        assert "running" in result(1).lower(), result(1)
        assert marker in result(2), result(2)
        step(b"/cshell\r", b"Backgroundterminals", b"#1", b"Running", str(pid).encode())
        time.sleep(.32)  # Picker guard against the Enter key that opened it.
        step(b"\r", marker.encode())
        os.write(master, b"\x1b")
        time.sleep(.15)
        step(b"Stop managed job 1 and check its status.\r", b"Allowthisaction?")
        assert len(server.requests) == 5 and server.child.exists()
        finish(6)
        assert not server.child.exists(), "managed job survived the stop request"
        assert "stop" in result(4).lower() or "cancel" in result(4).lower(), result(4)
        assert "cancel" in result(5).lower() or "stopped" in result(5).lower(), result(5)
        step(b"/cshell\r", b"Backgroundterminals", b"Cancelled")
        os.write(master, b"\x1b")
        time.sleep(.15)
        step(b"/mode plan\r", b"Planmode")
        step(b"Outline the plan.\r", b"Planchecked.", answer=SCRIPT[7])
        step(b"/mode agent\r", b"AgentWorkspace")
        step(b"/access read-only\r", b"Filechanges")
        step(b"Which operations are available?\r", b"Readonlychecked.", answer=SCRIPT[8])
        assert len(server.requests) == len(SCRIPT)
        for i, request in enumerate(server.requests):
            names = {tool["function"]["name"] for tool in request.get("tools", [])}
            assert (TOOL in names) == (i < 7), (i, names)
        saved = [m for m in history() if m["role"] == "tool"]
        assert [m["tool_call_id"] for m in saved] == ["job-0", "job-1", "job-2", "job-4", "job-5"]
        os.write(master, b"/quit\r")
        assert proc.wait(timeout=5) == 0
        print("PASS AI /cshell start, list, output, UI inspection, stop, process cleanup and access policy")
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=4)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
        # Clean up a failed test only if the PID still belongs to this fixture.
        if server.pidfile.exists() and server.pidfile.read_text().strip().isdigit():
            pid = int(server.pidfile.read_text())
            if (Path("/proc") / str(pid) / "cwd").resolve() == work:
                try:
                    os.kill(pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
        os.close(master)
        os.close(slave)


if __name__ == "__main__":
    with HTTPServer(("127.0.0.1", 0), Provider) as mock:
        thread = threading.Thread(target=mock.serve_forever, daemon=True)
        thread.start()
        try:
            with tempfile.TemporaryDirectory() as root:
                trial(Path(sys.argv[1]).resolve(), Path(root), mock)
        finally:
            mock.shutdown()
            thread.join()
