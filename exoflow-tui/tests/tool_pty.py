"""Linux release test using a local SSE server and the actual ExoFlow terminal.

Only model decisions are scripted. Check each SDK result returned over HTTP,
the workspace on disk, the terminal text and persisted history.
"""
import fcntl
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import pty
import re
import select
import struct
import subprocess
import sys
import tempfile
import termios
import threading
import time

EXE = Path(sys.argv[1]).resolve()
NAMES = set("ask_question create read write edit glob grep memory shell cshell tree fetch_site search wikipedia".split())
ACTIONS = [
    ("create", dict(filePath="index.html", content="<h1>Draft</h1>\n")),
    ("tree", dict(path=".", depth=2)),
    ("glob", dict(pattern="*.html", path=".")),
    ("grep", dict(pattern="Draft", path=".")),
    ("edit", dict(filePath="index.html", oldText="Draft", newText="Rain Garden")),
    ("read", dict(filePath="index.html")),
]


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        turn = len(self.server.requests)
        self.server.requests.append(body)
        if turn < len(ACTIONS):
            name, args = ACTIONS[turn]
            # Send one old spelling too. The next request must use its public ID.
            public = name if name == "tree" else name + "-exocore"
            raw = json.dumps(args)
            first = dict(index=0, id=f"turn-{turn}", type="function",
                         function=dict(name=public, arguments=raw[:5]))
            last = dict(index=0, function=dict(arguments=raw[5:]))
            deltas = [dict(tool_calls=[first]), dict(tool_calls=[last])]
            reason = "tool_calls"
        else:
            deltas = [dict(content="Verification complete.")]
            reason = "stop"
        events = [dict(choices=[dict(delta=delta)]) for delta in deltas]
        events.append(dict(choices=[dict(delta={}, finish_reason=reason)]))
        data = "".join("data: " + json.dumps(event) + "\n\n" for event in events)
        response = (data + "data: [DONE]\n\n").encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(response)))
        self.end_headers()
        self.wfile.write(response)


def trial(root, server, protocol, columns):
    root = Path(root)
    work = root / "site"
    data = root / "exocore/exoflow"
    profiles = root / "exocore/exFlow"
    work.mkdir()
    data.mkdir(parents=True)
    profiles.mkdir(mode=0o700)
    (data / "username.json").write_text('{"username":"Tester"}')
    profile = dict(name="local", model="site", protocol=protocol, tools=True,
                   endpoint=f"http://127.0.0.1:{server.server_port}/v1/chat/completions")
    (profiles / "providers.json").write_text(json.dumps([profile]))
    server.requests = []
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, columns, 0, 0))
    env = dict(HOME=str(root), TERM="xterm-256color", COLORTERM="truecolor", PATH=os.environ["PATH"])
    proc = subprocess.Popen([EXE, "--model", "custom/local", "--yes"], start_new_session=True, stdin=slave,
                            stdout=slave, stderr=slave, cwd=work, env=env)
    output = bytearray()

    def visible():
        # Highlighted HTML can change ANSI styles inside a single tag.
        return re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]", b"", output)

    def until(marker):
        deadline = time.monotonic() + 10
        while marker not in visible() and time.monotonic() < deadline:
            if select.select([master], [], [], .2)[0]:
                output.extend(os.read(master, 65536))
            if proc.poll() is not None:
                break
        assert marker in visible(), (len(server.requests), output[-350:])

    try:
        until(b"ExoFlow")
        os.write(master, b"Create index.html, find Draft, replace it with Rain Garden and verify.\r")
        until(b"Verification complete")
        # The first frame can still be a live stream. Wait for the terminal
        # to persist the completed turn before issuing another command.
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            files = list((data / "sessions").glob("*.json"))
            if files and json.loads(files[0].read_text())["messages"][-1]["content"] == "Verification complete.":
                break
            if select.select([master], [], [], .1)[0]:
                output.extend(os.read(master, 65536))
        else:
            raise AssertionError("The final answer was not persisted")
        # Inspect the last read through the live group. The SDK results
        # should reach the model without spilling file bodies into chat.
        assert b"<h1>" not in visible()
        os.write(master, b"\x0f" + b"\t" * len(ACTIONS) + b"\r")
        until(b"<h1>")
        os.write(master, b"\x1b")
        time.sleep(.1)
        os.write(master, b"/quit\r")
        assert proc.wait(timeout=5) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
        os.close(slave)
    assert (work / "index.html").read_text() == "<h1>Rain Garden</h1>\n"
    assert len(server.requests) == len(ACTIONS) + 1
    assert not any(v in output for v in [b'"tools":', b'"tool_calls":', b'"filePath":', b'[Tool call:'])
    session = json.loads(next((data / "sessions").glob("*.json")).read_text())
    history = session["messages"]
    assert history[-1]["content"] == "Verification complete."
    assert len(history) == len(ACTIONS) * 2 + 2
    for i, (name, args) in enumerate(ACTIONS):
        req = server.requests[i+1]
        advertised = {tool["function"]["name"] for tool in req["tools"]}
        assert advertised == {tool + "-exocore" for tool in NAMES}, advertised
        call = req["messages"][-2]["tool_calls"][0]
        result = req["messages"][-1]
        assert call == history[2*i+1]["tool_calls"][0]
        assert call["function"]["name"] == name + "-exocore"
        assert json.loads(call["function"]["arguments"]) == args
        assert result["role"] == "tool" and result["tool_call_id"] == f"turn-{i}"
        assert "Completed" in result["content"], result["content"]
        if name == "read":
            assert "<h1>Rain Garden</h1>" in result["content"]
        if name == "grep":
            assert "Draft" in result["content"] and "index.html" in result["content"]
    print(f"PASS {protocol} at {columns} columns, {len(NAMES)} schemas, 6 real SDK actions, session and final files verified")


with HTTPServer(("127.0.0.1", 0), Provider) as mock:
    thread = threading.Thread(target=mock.serve_forever, daemon=True)
    thread.start()
    try:
        for protocol, columns in [("chat", 90), ("exocore", 38)]:
            with tempfile.TemporaryDirectory() as path:
                trial(path, mock, protocol, columns)
    finally:
        mock.shutdown()
        thread.join()
