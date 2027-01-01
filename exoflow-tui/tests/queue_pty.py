"""Exercise Enter during an active turn with a Linux PTY and a loopback model.

Run python3 tests/queue_pty.py target/debug/exoflow. Each case gets its own
temporary home, workspace and session. Only the model responses are scripted.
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

from deepseek_pty import test_tls

FOLLOWUP = "Include a brief summary."
FIRST = "The first answer is complete."
FINAL = "Summary delivered."
TOOL = "read-exocore"
ARGS = dict(filePath="marker.txt")


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        turn = len(self.server.requests)
        self.server.requests.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
        if turn > 1:
            return self.send_error(400, "Unexpected extra generation")
        if turn == 0 and not self.server.release.wait(15):
            return self.send_error(500, "Timed out waiting for queued input")
        if "message" in self.server.requests[-1]:
            # Text-only adapter with a large tool result between two user instructions.
            response = FINAL if turn else json.dumps(dict(tools=[dict(name=TOOL, input=ARGS)]))
            body = json.dumps(dict(response=response)).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if turn == 0 and self.server.use_tool:
            call = dict(index=0, id="read-marker", type="function",
                        function=dict(name=TOOL, arguments=json.dumps(ARGS)))
            delta, reason = dict(tool_calls=[call]), "tool_calls"
        else:
            delta, reason = dict(content=FIRST if turn == 0 else FINAL), "stop"
        events = [dict(choices=[dict(delta=delta)]),
                  dict(choices=[dict(delta={}, finish_reason=reason)])]
        data = "".join("data: " + json.dumps(event) + "\n\n" for event in events)
        body = (data + "data: [DONE]\n\n").encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def trial(exe, root, server, use_tool, deepseek=False):
    server.use_tool = use_tool
    server.requests = []
    server.release = threading.Event()
    prompt = "Read marker.txt." if use_tool else "Tell me a short story."
    work = root / "workspace"
    work.mkdir()
    evidence = f"marker-{root.name}"
    bulk = "abc123def456\n" * 900 + "END-MARKER" if deepseek else ""
    (work / ARGS["filePath"]).write_text(evidence + "\n" + bulk)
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

    def resize(cols):
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, cols, 0, 0))

    resize(100)
    env = dict(HOME=str(root), TERM="xterm-256color", COLORTERM="truecolor", PATH=os.environ["PATH"])
    model = "custom/local"
    if deepseek:
        model = "deepseek-free"
        env["SSL_CERT_FILE"] = str(root / "ca.pem")
        extension = data / "models/free/deepseek"
        extension.mkdir(parents=True)
        endpoint = dict(path="/mock", messageField="message", toolCallFormat="json")
        (extension / "provider.json").write_text(json.dumps(dict(
            baseUrl=f"https://127.0.0.1:{server.server_port}", chatEndpoints={model: endpoint})))
    proc = subprocess.Popen([exe, "--model", model], start_new_session=True,
                            stdin=slave, stdout=slave, stderr=slave, cwd=work, env=env)

    def history():
        session = next((data / "sessions").glob("*.json"), None)
        return json.loads(session.read_text())["messages"] if session else []

    def completed():
        messages = history()
        if deepseek and not list((data / "checkpoints").glob("*.json")):
            return False
        return messages and messages[-1]["content"] == FINAL

    def until(marker, ready=lambda: True, redraw=False):
        buf = bytearray()
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline and proc.poll() is None:
            if select.select([master], [], [], .05)[0]:
                buf.extend(os.read(master, 65536))
            frame = buf
            if redraw:
                # Resize can cause multiple paints. Use one complete synchronized frame.
                _, clear, frame = buf.rpartition(b"\x1b[2J")
                if not clear or b"\x1b[?2026l" not in frame:
                    continue
            visible = re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]|\s", b"", frame)
            if marker in visible and ready():
                return visible
        raise AssertionError((use_tool, marker, len(server.requests), buf[-450:]))

    try:
        until(b"ExoFlow")
        os.write(master, (prompt + "\r").encode())
        until(b"", lambda: bool(server.requests))
        os.write(master, (FOLLOWUP + "\r").encode())
        until(b"1queued")
        assert len(server.requests) == 1
        server.release.set()
        final = FINAL.replace(" ", "").encode()
        until(final, completed)

        # Count a fresh frame, excluding the draft, queue preview and stream redraws.
        resize(110)
        os.kill(proc.pid, signal.SIGWINCH)
        screen = until(final, redraw=True)
        for text in [prompt, FOLLOWUP, FINAL] + ([] if use_tool else [FIRST]):
            assert screen.count(text.replace(" ", "").encode()) == 1, (text, screen)
        assert b"1queued" not in screen
        os.write(master, b"/quit\r")
        assert proc.wait(timeout=5) == 0
    finally:
        server.release.set()
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
        os.close(slave)

    first, second = server.requests
    if deepseek:
        sent = second["message"]
        assert FOLLOWUP not in first["message"]
        assert all(len(m["message"].encode("utf-16-le")) // 2 <= 20000 for m in server.requests)
        labels = [prompt, evidence, "END-MARKER", FOLLOWUP]
        assert all(sent.count(label) == 1 for label in labels)
        positions = [sent.index(label) for label in labels]
        assert positions == sorted(positions)
        checkpoint, = (data / "checkpoints").glob("*.json")
        original = json.loads(checkpoint.read_text())["messages"]
        assert [m["role"] for m in original] == ["user", "assistant", "tool", "user", "assistant"]
        assert original[-2]["content"] == FOLLOWUP
        print("PASS DeepSeek retained the objective, tool preview and follow-up across automatic compaction")
        return
    assert first["messages"][-1]["content"] == prompt
    assert FOLLOWUP not in json.dumps(first) and evidence not in json.dumps(first)
    assert second["messages"][0]["role"] == "system"
    sent = second["messages"][1:]
    saved = history()
    assert saved[-1]["role"] == "assistant" and saved[-1]["content"] == FINAL
    for messages in (sent, saved[:-1]):
        roles = [m["role"] for m in messages]
        assert roles == (["user", "assistant", "tool", "user"] if use_tool
                         else ["user", "assistant", "user"]), roles
        assert messages[0]["content"] == prompt and messages[-1]["content"] == FOLLOWUP
        if use_tool:
            call, = messages[1]["tool_calls"]
            assert call["function"]["name"] == TOOL and json.loads(call["function"]["arguments"]) == ARGS
            assert messages[2]["tool_call_id"] == call["id"] == "read-marker"
            assert evidence in messages[2]["content"]
        else:
            assert messages[1]["content"] == FIRST and not messages[1].get("tool_calls")
    when = "after the tool result" if use_tool else "after the plain answer"
    print(f"PASS Enter queued one follow-up {when}, verified request, transcript and session")


if __name__ == "__main__":
    for deepseek in (False, True):
        with tempfile.TemporaryDirectory() as tmp, HTTPServer(("127.0.0.1", 0), Provider) as mock:
            root = Path(tmp)
            if deepseek:
                mock.socket = test_tls(root).wrap_socket(mock.socket, server_side=True)
            thread = threading.Thread(target=mock.serve_forever, daemon=True)
            thread.start()
            try:
                if deepseek:
                    trial(Path(sys.argv[1]).resolve(), root, mock, True, deepseek=True)
                else:
                    for use_tool in (True, False):
                        with tempfile.TemporaryDirectory() as home:
                            trial(Path(sys.argv[1]).resolve(), Path(home), mock, use_tool)
            finally:
                mock.shutdown()
                thread.join()
