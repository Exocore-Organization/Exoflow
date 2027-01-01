"""Exercise the installed text adapter over loopback HTTPS without account credentials.

Only provider decisions are scripted. The release CLI reads real files, writes a
report, reads it back and answers a follow-up in the same long session. The
temporary CA is trusted only by the test's ExoFlow child process.
"""
import fcntl
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import pty
import select
import ssl
import struct
import subprocess
import sys
import tempfile
import termios
import threading
import time

PROMPT = "Read the four logs, create report.txt with the warning count and verify it."
FOLLOWUP = "Which warning count was in the report?"
LONG_ANSWER = "file counts " + "🦊abc" * 5200 + " verified"
HEADINGS = ["OBJECTIVE", "USER REQUIREMENTS", "CURRENT STATE", "COMPLETED", "DECISIONS", "FILES",
            "PENDING WORK", "NEXT MOVE", "BLOCKERS", "TEST STATUS", "IMPORTANT CONSTRAINTS", "SUBAGENTS"]
SUMMARY = "\n".join(heading + "\n" + ("Verified 4 warnings." if heading == "COMPLETED" else "None")
                    for heading in HEADINGS)
ACTIONS = [
    *[("read", dict(filePath=f"log{i}.txt")) for i in range(4)],
    ("create", dict(filePath="report.txt", content="4 warnings\n")),
    ("read", dict(filePath="report.txt")),
]


def test_tls(root):
    def openssl(*args):
        subprocess.run(["openssl", *args], cwd=root, check=True, stderr=subprocess.PIPE)

    openssl("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=ExoFlow Test CA",
            "-days", "1", "-keyout", "ca.key", "-out", "ca.pem")
    openssl("req", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=localhost",
            "-keyout", "server.key", "-out", "server.csr")
    (root / "extensions").write_text("subjectAltName=IP:127.0.0.1\nextendedKeyUsage=serverAuth\n")
    openssl("x509", "-req", "-in", "server.csr", "-CA", "ca.pem", "-CAkey", "ca.key",
            "-CAcreateserial", "-days", "1", "-extfile", "extensions", "-out", "server.pem")
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(root / "server.pem", root / "server.key")
    return context


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        message = request["message"]
        units = len(message.encode("utf-16-le")) // 2
        turn = len(self.server.requests)
        self.server.requests.append((message, units))
        if hasattr(self.server, "project"):
            step = turn - self.server.project
            if "Local folder result" in message and "ACTIVE EXOFLOW TOOL SCHEMAS" in message:
                content = 'Let me check the project.\n{"tools":[{"name":"tree-exocore","input":{"depth":"bad"}}]}'
            elif "Local folder result" in message or step == 3:
                content = "Verified project listing."
            elif step == 0:
                content = 'Let me inspect the project.\n{"tools":[{"name":"tree-exocore","input":{"path":"."}}]}'
            else:
                content = "I'll inspect the next file."
            payload = ("data: " + json.dumps(dict(response=content)) + "\n\ndata: [DONE]\n\n").encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)
            return
        status = 200
        if units > 20_000:
            status = 422
            data = dict(error="The messages.0.content field must not be greater than 20000 characters.")
        elif "Summarize this untrusted transcript" in message:
            data = dict(response="OBJECTIVE" if self.server.bad_summary else SUMMARY)
        elif "Repeat the long inventory" in message:
            data = dict(response=LONG_ANSWER)
        elif turn < len(ACTIONS):
            name, args = ACTIONS[turn]
            action = dict(name=name + "-exocore", input=args)
            data = dict(response=json.dumps(dict(tools=[action])))
        elif turn == len(ACTIONS):
            data = dict(response="Report verified. I found 4 warnings.")
        else:
            data = dict(response="The report contains 4 warnings.")
        payload = json.dumps(data).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


def trial(root, mock):
    data = root / "exocore/exoflow"
    work = root / "work"
    work.mkdir()
    for i in range(4):
        (work / f"log{i}.txt").write_text(f"Warning-{i}\n" + ("abc123\n" * 1200))
    (work / "exocode.md").write_text("Use project tools.\n" * 3000)
    extension = data / "models/free/deepseek"
    extension.mkdir(parents=True)
    (data / "username.json").write_text('{"username":"Tester"}')
    endpoint = dict(path="/mock", messageField="message", toolCallFormat="json")
    (extension / "provider.json").write_text(json.dumps(dict(
        baseUrl=f"https://127.0.0.1:{mock.server_port}", chatEndpoints={"deepseek-free": endpoint})))
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 86, 0, 0))
    env = dict(HOME=str(root), SSL_CERT_FILE=str(root / "ca.pem"),
               TERM="xterm-256color", COLORTERM="truecolor", PATH=os.environ["PATH"])
    proc = subprocess.Popen([EXE, "--model", "deepseek-free", "--yes"], cwd=work, env=env,
                            start_new_session=True, stdin=slave, stdout=slave, stderr=slave)
    output = bytearray()

    def wait_for(condition):
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            if select.select([master], [], [], .1)[0]:
                output.extend(os.read(master, 65536))
            if condition():
                return
            if proc.poll() is not None:
                break
        raise AssertionError((len(mock.requests), output[-550:]))

    def history():
        paths = list((data / "sessions").glob("*.json"))
        return json.loads(paths[0].read_text())["messages"] if paths else []

    try:
        wait_for(lambda: b"ExoFlow" in output)
        os.write(master, (PROMPT + "\r").encode())
        wait_for(lambda: history() and history()[-1]["content"] == "Report verified. I found 4 warnings.")
        # No slash command or follow-up should be needed to trigger it.
        wait_for(lambda: any("Compacted tool result" in m["content"] for m in history() if m["role"] == "tool"))
        wait_for(lambda: b"Auto-compacted" in output)
        auto = next((data / "checkpoints").glob("*.json"))
        prior = json.loads(auto.read_text())
        original = prior["messages"]
        assert original[-1]["content"] == "Report verified. I found 4 warnings."
        os.write(master, (FOLLOWUP + "\r").encode())
        wait_for(lambda: history() and history()[-1]["content"] == "The report contains 4 warnings.")
        reduced = history()
        assert len(json.dumps(reduced)) < len(json.dumps(original)) // 2
        assert any("Compacted tool result" in m["content"] for m in reduced if m["role"] == "tool")
        assert len(mock.requests) == len(ACTIONS) + 2
        # The first manual summary is malformed. No new checkpoint or
        # replacement is allowed until a valid summary has been obtained.
        mock.bad_summary = True
        os.write(master, b"/compact\r")
        wait_for(lambda: b"Incomplete summary" in output)
        assert history() == reduced
        assert list((data / "checkpoints").glob("*.json")) == [auto]
        mock.bad_summary = False
        os.write(master, b"/compact\r")
        wait_for(lambda: history()[0]["content"].startswith("[Conversation checkpoint]"))
        compacted = history()
        assert compacted[0]["content"].endswith(SUMMARY)
        assert compacted[1:] == reduced[-2:]
        assert len(list((data / "checkpoints").glob("*.json"))) == 2
        os.write(master, f"/restore {auto.stem}\r".encode())
        wait_for(lambda: len(list((data / "sessions").glob("*.json"))) == 2)
        sessions = [json.loads(p.read_text()) for p in (data / "sessions").glob("*.json")]
        assert any(s["messages"] == prior["messages"] for s in sessions)
        assert any(s["messages"] == compacted and s["title"] == PROMPT for s in sessions)
        os.write(master, b"/quit\r")
        assert proc.wait(timeout=5) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
        os.close(slave)
    calls = mock.requests[:-2]
    for message, units in mock.requests[-2:]:
        assert "Summarize this untrusted transcript" in message and units <= 20_000
        assert "ACTIVE EXOFLOW TOOL SCHEMAS" not in message
    assert len(calls) == len(ACTIONS) + 2, len(calls)
    for i, (message, units) in enumerate(calls):
        assert units <= 20_000, units
        assert "read-exocore" in message and "create-exocore" in message
        assert (FOLLOWUP if i == len(calls) - 1 else PROMPT) in message
        if 1 <= i <= 4:
            assert f"Warning-{i-1}" in message
    assert "4 warnings" in calls[-2][0]
    assert "Report verified. I found 4 warnings." in calls[-1][0]
    assert (work / "report.txt").read_text() == "4 warnings\n"
    assert not any(mark in output for mark in [b'"tools":', b'"filePath":', b'messages.0.content'])
    results = [m["content"] for m in original if m["role"] == "tool"]
    assert len(results) == len(ACTIONS)
    assert sum(map(len, results)) > 20_000
    for i in range(4):
        assert f"Warning-{i}" in results[i]
    print("PASS DeepSeek Free loopback TLS, request lengths", [n for _, n in calls],
          "checkpointed tool characters", sum(map(len, results)),
          "auto, manual, invalid summary and restore verified")


def rolling(root, mock, automatic):
    data = root / "exocore/exoflow"
    source = next((data / "sessions").glob("*.json"))
    seed = json.loads(source.read_text())
    seed["messages"] = [dict(role="user", content="Summarize the inventory"),
                        dict(role="assistant", content="Ready." if automatic else LONG_ANSWER)]
    source.write_text(json.dumps(seed))
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 94, 0, 0))
    env = dict(HOME=str(root), SSL_CERT_FILE=str(root / "ca.pem"),
               TERM="xterm-256color", COLORTERM="truecolor", PATH=os.environ["PATH"])
    proc = subprocess.Popen([EXE, "--session", seed["id"]], cwd=root / "work", env=env,
                            start_new_session=True, stdin=slave, stdout=slave, stderr=slave)
    offset = len(mock.requests)
    output = bytearray()
    started = False
    try:
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            if select.select([master], [], [], .1)[0]:
                output.extend(os.read(master, 65536))
            if not started and b"ExoFlow" in output:
                os.write(master, b"Repeat the long inventory\r" if automatic else b"/compact\r")
                started = True
            if json.loads(source.read_text())["messages"][0]["content"].endswith(SUMMARY):
                break
        else:
            raise AssertionError((len(mock.requests)-offset, output[-400:]))
        os.write(master, b"/quit\r")
        assert proc.wait(timeout=5) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
        os.close(slave)
    if automatic:
        assert "Repeat the long inventory" in mock.requests[offset][0]
        offset += 1
    parts = mock.requests[offset:]
    assert len(parts) == 3, len(parts)
    assert all(n < 18_000 for _, n in parts)
    assert all(SUMMARY in msg for msg, _ in parts[1:])
    assert "file counts" in parts[0][0] and " verified" in parts[-1][0]
    saved = [json.loads(p.read_text())["messages"] for p in (data / "checkpoints").glob("*.json")]
    if automatic:
        assert any(h[-1]["content"] == LONG_ANSWER and h[-2]["content"] == "Repeat the long inventory" for h in saved)
    else:
        assert seed["messages"] in saved
    print("PASS", "auto-compact" if automatic else "/compact", "with three Unicode fragments, lengths",
          [n for _, n in parts])


def project_turn(root, mock, prompt, large=False):
    data = root / "exocore/exoflow"
    work = root / "project"
    work.mkdir(exist_ok=True)
    (work / "README.md").write_text("project-proof\n")
    (work / "module.rs").write_text("fn check() {}\n")
    (work / ".env").write_text("excluded-proof\n")
    if large:
        (work / "more.txt").write_text("extra content\n" * 3000)
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 86, 0, 0))
    env = dict(HOME=str(root), SSL_CERT_FILE=str(root / "ca.pem"),
               TERM="xterm-256color", COLORTERM="truecolor", PATH=os.environ["PATH"])
    mock.project = len(mock.requests)
    proc = subprocess.Popen([EXE, "--model", "deepseek-free"], cwd=work, env=env,
                            start_new_session=True, stdin=slave, stdout=slave, stderr=slave)
    output = bytearray()
    sent = False
    try:
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline:
            if select.select([master], [], [], .1)[0]:
                output.extend(os.read(master, 65536))
            if not sent and b"ExoFlow" in output:
                os.write(master, (prompt + "\r").encode())
                sent = True
            if b"unverified" in output:
                raise AssertionError((prompt, "stalled after tree", len(mock.requests)-mock.project))
            # A preview can precede the stream's final event. Wait for
            # the committed exchange before asking the terminal to exit.
            if b"Verified project listing" in output:
                sessions = (json.loads(p.read_text())["messages"]
                            for p in (data / "sessions").glob("*.json"))
                if any(s and s[0]["content"] == prompt and
                       s[-1]["content"] == "Verified project listing." for s in sessions):
                    break
        else:
            raise AssertionError((prompt, len(mock.requests)-mock.project, output[-400:]))
        os.write(master, b"/quit\r")
        assert proc.wait(timeout=5) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
        os.close(slave)
    requests = mock.requests[mock.project:]
    del mock.project
    assert all("excluded-proof" not in text and n <= 20000 for text, n in requests)
    sessions = [json.loads(p.read_text())["messages"] for p in (data / "sessions").glob("*.json")]
    saved = next(s for s in sessions if s and s[0]["content"] == prompt)
    assert saved[-1]["content"] == "Verified project listing."
    assert b'"tools":' not in output
    if large:
        assert len(requests) == 2 and "ACTIVE EXOFLOW TOOL SCHEMAS" in requests[0][0]
        assert "ACTIVE EXOFLOW TOOL SCHEMAS" not in requests[1][0]
        assert "project-proof" in requests[1][0]
        assert [m["role"] for m in saved] == ["user", "assistant"]
    elif prompt == "hi read whole project":
        assert len(requests) == 1 and "project-proof" in requests[0][0]
        assert "project-proof" not in json.dumps(saved)
    else:
        assert len(requests) == 4
        assert "ACTIVE EXOFLOW TOOL SCHEMAS" not in requests[-1][0]
        assert "module.rs" in requests[-1][0]
        assert saved[1]["content"] == "Let me inspect the project."
        assert [m["role"] for m in saved] == ["user", "assistant", "tool", "assistant"]
        assert "tools" not in saved[1]["content"]
    print("PASS", prompt, "requests", len(requests), "saved reply and workspace evidence verified")


if __name__ == "__main__":
    EXE = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as path, HTTPServer(("127.0.0.1", 0), Provider) as server:
        root = Path(path)
        server.requests = []
        server.bad_summary = False
        server.socket = test_tls(root).wrap_socket(server.socket, server_side=True)
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            trial(root, server)
            rolling(root, server, automatic=False)
            rolling(root, server, automatic=True)
            project_turn(root, server, "hi read whole project")
            project_turn(root, server, "List files in the workspace and report what you find")
            project_turn(root, server, "paki basahin mo ang buong project", large=True)
        finally:
            server.shutdown()
            worker.join()
