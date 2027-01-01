"""Exercise ChatGPT Free tool recovery and a real managed server in a Linux PTY.

Run python3 -B tests/chatgpt_pty.py target/debug/exoflow. Only the HTTPS
provider replies are scripted. Both servers bind ephemeral loopback ports.
"""
from contextlib import closing
import fcntl
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import pty
import re
import select
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import termios
import time

from deepseek_pty import test_tls

PROMPT = "Create a local shop server, verify / and /api/products, check the logs and stop it."
CLAIM = "Hindi available ang ExoFlow local file tools."
FINAL = "Both shop routes returned 200. The server stopped."
APP = '''from http.server import BaseHTTPRequestHandler, HTTPServer
import os
from pathlib import Path

class Shop(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/":
            body = b"<h1>Local shop</h1>"
            mime = "text/html"
        elif self.path == "/api/products":
            body = b'[{"name":"Mango"}]'
            mime = "application/json"
        else:
            return self.send_error(404)
        self.send_response(200)
        self.send_header("Content-Type", mime)
        self.end_headers()
        self.wfile.write(body)

with HTTPServer(("127.0.0.1", 0), Shop) as server:
    Path("ready.tmp").write_text(f"{os.getpid()} {server.server_port}")
    Path("ready.tmp").rename("ready")
    server.serve_forever()
'''
ACTIONS = [
    dict(name="create-exocore", input=dict(filePath="shop.py", content=APP)),
    dict(name="cshell-exocore", input=dict(action="start", command="exec python3 shop.py")),
    dict(name="cshell-exocore", input=dict(action="output", id=1)),
    dict(name="cshell-exocore", input=dict(action="stop", id=1)),
    dict(name="cshell-exocore", input=dict(action="list")),
]
REPLIES = [CLAIM, *ACTIONS, FINAL]


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        turn = len(self.server.requests)
        self.server.requests.append(request["message"])
        reply = REPLIES[turn]
        if isinstance(reply, dict):
            reply = "<escape>" + json.dumps(dict(tools=[reply])) + "</escape>"
        payload = json.dumps(dict(response=reply)).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


def wait_for(condition, reason):
    deadline = time.monotonic() + 5
    while not condition():
        if time.monotonic() > deadline:
            raise AssertionError(reason)
        time.sleep(.02)


def verify_shop(port):
    for path, mime, expected in [
        ("/", "text/html", b"<h1>Local shop</h1>"),
        ("/api/products", "application/json", b'[{"name":"Mango"}]'),
    ]:
        with closing(HTTPConnection("127.0.0.1", port, timeout=2)) as conn:
            conn.request("GET", path)
            response = conn.getresponse()
            assert response.status == 200 and response.getheader("Content-Type") == mime
            assert response.read() == expected


def trial(exe, root, mock):
    work = root / "workspace"
    work.mkdir()
    ready = work / "ready"
    data = root / "exocore/exoflow"
    extension = data / "models/free/chatgpt"
    extension.mkdir(parents=True)
    (data / "username.json").write_text('{"username":"Tester"}')
    (data / "settings.json").write_text(json.dumps(dict(
        subagentEnabled=False, disabledMcp=["exomotion"])))
    endpoint = dict(path="/mock", messageField="message", toolCallFormat="json")
    (extension / "provider.json").write_text(json.dumps(dict(
        baseUrl=f"https://127.0.0.1:{mock.server_port}", chatEndpoints={"chatgpt-free": endpoint})))
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 36, 110, 0, 0))
    env = dict(HOME=str(root), SSL_CERT_FILE=str(root / "ca.pem"),
               TERM="xterm-256color", COLORTERM="truecolor", PATH=os.environ["PATH"])
    proc = subprocess.Popen([exe, "--model", "chatgpt-free", "--yes"], cwd=work, env=env,
                            start_new_session=True, stdin=slave, stdout=slave, stderr=slave)
    requests = mock.requests = []
    output = bytearray()
    sent = False
    approvals = []
    offset = 0
    action = None
    visible = b""
    try:
        deadline = time.monotonic() + 20
        while proc.poll() is None and time.monotonic() < deadline:
            readable, _, _ = select.select([master, mock], [], [], .08)
            if master in readable:
                output.extend(os.read(master, 65536))
            if not sent and b"ExoFlow" in output:
                os.write(master, (PROMPT + "\r").encode())
                sent = True
            # Hold the next provider reply until the real job is ready.
            if mock in readable:
                turn = len(requests)
                assert turn < len(REPLIES), "Unexpected extra generation"
                reply = REPLIES[turn]
                action = reply["input"].get("action") if isinstance(reply, dict) else None
                if action == "output":
                    wait_for(ready.exists, "Shop never started")
                    pid, port = map(int, ready.read_text().split())
                    child = Path("/proc") / str(pid)
                    assert (child / "cwd").resolve() == work
                    verify_shop(port)
                    time.sleep(.45)  # /cshell batches output for 200 ms.
                elif action == "list":
                    wait_for(lambda: not child.exists(), "Shop survived the stop request")
                    with socket.socket() as probe:
                        assert probe.connect_ex(("127.0.0.1", port)) != 0
                    time.sleep(.15)  # Let the terminal receive the job completion event.
                offset = len(output)
                mock.handle_request()
            visible = re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]|\s", b"", output[offset:])
            if b"Allowthisaction?" in visible and action not in approvals:
                assert action in ("start", "stop"), "Only start and stop should prompt"
                approvals.append(action)
                os.write(master, b"y")
            if len(requests) == len(REPLIES):
                saved = next((data / "sessions").glob("*.json"))
                history = json.loads(saved.read_text())["messages"]
                if FINAL.replace(" ", "").encode() in visible and history[-1]["content"] == FINAL:
                    break
        else:
            raise AssertionError((len(requests), visible[-550:]))
        os.write(master, b"/quit\r")
        assert proc.wait(timeout=5) == 0
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=4)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()
        if ready.exists():
            pid = int(ready.read_text().split()[0])
            if (Path("/proc") / str(pid) / "cwd").resolve() == work:
                try:
                    os.kill(pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
        os.close(master)
        os.close(slave)

    assert approvals == ["start", "stop"]
    assert (work / "shop.py").read_text() == APP
    for text in requests:
        assert PROMPT in text and CLAIM not in text
        catalog = text.partition("## ACTIVE EXOFLOW TOOL SCHEMAS")[2].partition("\n\nUser:")[0]
        assert "- create-exocore" in catalog and "- cshell-exocore" in catalog
    assert [i for i, text in enumerate(requests) if "The host still offers" in text] == [1]
    transcript = json.dumps(history)
    assert CLAIM not in transcript and "The host still offers" not in transcript
    assert [m["role"] for m in history] == ["user"] + ["assistant", "tool"] * len(ACTIONS) + ["assistant"]
    # Each action follows the initial recovery and precedes its result by one request.
    for action, message, reply, request in zip(ACTIONS, history[1:-1:2], history[2::2], requests[2:]):
        call, = message["tool_calls"]
        assert call["function"]["name"] == action["name"]
        assert json.loads(call["function"]["arguments"]) == action["input"]
        assert reply["tool_call_id"] == call["id"] and reply["content"] in request
    _, started, logs, stopping, listed = (m["content"] for m in history if m["role"] == "tool")
    assert "Started job #1" in started
    assert "Running" in logs and f"PID {pid}" in logs
    for path in ["/", "/api/products"]:
        assert f'GET {path} HTTP/1.1" 200' in logs, logs
    assert "Stopping job #1" in stopping
    assert "Cancelled" in listed
    assert b'"tools":' not in output
    print("PASS ChatGPT Free loopback TLS, one tool recovery, create, live shop routes, /cshell logs and cleanup")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp, HTTPServer(("127.0.0.1", 0), Provider) as mock:
        root = Path(tmp)
        mock.socket = test_tls(root).wrap_socket(mock.socket, server_side=True)
        trial(Path(sys.argv[1]).resolve(), root, mock)
