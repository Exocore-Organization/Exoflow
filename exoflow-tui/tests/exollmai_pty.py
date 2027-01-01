"""Run ExoFlow against a loopback ExoLlmAI service with and without native tools.

The model replies are scripted. The terminal, model metadata refresh, workspace
read, tool result, follow-up request and saved session use the real application.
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

MODEL = "local/site"
PROMPT = "Read index.html and verify the page heading."
ANSWER = "Heading verified."
TOOL = "read-exocore"
ARGS = {"filePath": "index.html"}
HIDDEN = "private-thinking-fixture"


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def send(self, content_type, payload):
        body = payload.encode()
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path == "/v1/models":
            row = dict(id=MODEL, name="Site", supports_tools=self.server.native)
            document = dict(data=[row])
        elif self.path == "/v1/models/site":
            document = dict(model=dict(modelId="site", platform="local", enabled=True,
                                       contextWindow=262144))
        else:
            return self.send_error(404)
        self.send("application/json", json.dumps(document))

    def do_POST(self):
        if self.path != "/v1/chat/completions":
            return self.send_error(404)
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        turn = len(self.server.requests)
        self.server.requests.append(body)
        reason = "stop"
        if turn == 0 and self.server.native:
            call = dict(index=0, id="read-site", type="function",
                        function=dict(name=TOOL, arguments=json.dumps(ARGS)))
            deltas = [dict(tool_calls=[call])]
            reason = "tool_calls"
        elif turn == 0:
            action = json.dumps(dict(tools=[dict(name=TOOL, input=ARGS)]))
            deltas = [dict(content=action[:12]), dict(content=action[12:])]
        elif turn == 1 and self.server.native:
            deltas = [dict(content=None, reasoning_content=HIDDEN)]
        elif turn == 2 and self.server.native and body["stream"] is False:
            final = dict(message=dict(role="assistant", content=ANSWER), finish_reason="stop")
            return self.send("application/json", json.dumps(dict(choices=[final])))
        elif turn == 1 and not self.server.native:
            deltas = [dict(content=ANSWER)]
        else:
            return self.send_error(400, "Unexpected extra model request")
        events = [dict(choices=[dict(delta=delta)]) for delta in deltas]
        events.append(dict(choices=[dict(delta={}, finish_reason=reason)]))
        stream = "".join("data: " + json.dumps(event) + "\n\n" for event in events)
        self.send("text/event-stream", stream + "data: [DONE]\n\n")


def trial(exe, root, server, native):
    server.native = native
    server.requests = []
    work = root / "site"
    work.mkdir()
    evidence = f"<h1>{root.name}</h1>"
    (work / "index.html").write_text(evidence + "\n")
    data = root / "exocore/exoflow"
    data.mkdir(parents=True)
    (data / "username.json").write_text('{"username":"Tester"}')
    profiles = root / "exocore/exFlow/providers.json"
    profiles.parent.mkdir(mode=0o700)
    profile = dict(name="exollmai-site", model=MODEL, protocol="chat", tools=native,
                   endpoint=f"http://127.0.0.1:{server.server_port}/v1/chat/completions")
    profiles.write_text(json.dumps([profile]))
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 96, 0, 0))
    env = dict(HOME=str(root), XDG_DATA_HOME=str(root / "data"), PATH=os.environ["PATH"],
               TERM="xterm-256color", COLORTERM="truecolor")
    proc = subprocess.Popen([exe, "--model", "custom/exollmai-site"], start_new_session=True,
                            stdin=slave, stdout=slave, stderr=slave, cwd=work, env=env)
    output = bytearray()

    def visible():
        return re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]|\s", b"", output)

    def until(marker, ready=lambda: True):
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline and proc.poll() is None:
            if marker in visible() and ready():
                return
            if select.select([master], [], [], .1)[0]:
                output.extend(os.read(master, 65536))
        raise AssertionError((marker, native, len(server.requests), visible()[-450:]))

    def saved():
        session = next((data / "sessions").glob("*.json"), None)
        history = json.loads(session.read_text())["messages"] if session else []
        return history and history[-1]["content"] == ANSWER

    try:
        until(b"ExoFlow", lambda: json.loads(profiles.read_text())[0].get("context") == 262144)
        assert not server.requests, "Model metadata lookup should never issue a chat probe"
        os.write(master, (PROMPT + "\r").encode())
        until(b"Headingverified", saved)
        os.write(master, b"/context\r")
        until(b"256000window")
        os.write(master, b"\x1b")
        time.sleep(.12)
        os.write(master, b"/quit\r")
        assert proc.wait(timeout=5) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
        os.close(slave)

    for marker in [b'"tools":', b'"tool_calls":', b'"filePath":', HIDDEN.encode(), b"Emptyproviderresponse"]:
        assert marker not in visible(), marker
    history = json.loads(next((data / "sessions").glob("*.json")).read_text())["messages"]
    assert [m["role"] for m in history] == ["user", "assistant", "tool", "assistant"]
    assert history[0]["content"] == PROMPT and history[-1]["content"] == ANSWER
    assert HIDDEN not in json.dumps(history)
    call, = history[1]["tool_calls"]
    assert call["function"]["name"] == TOOL and json.loads(call["function"]["arguments"]) == ARGS
    assert call["id"] and call["id"] == history[2]["tool_call_id"]
    assert evidence in history[2]["content"]
    requests = server.requests
    assert [r["stream"] for r in requests] == ([True, True, False] if native else [True, True])
    assert all(r["model"] == MODEL for r in requests)
    assert evidence not in json.dumps(requests[0])
    followup = requests[1]["messages"]
    assert evidence in followup[-1]["content"]
    if native:
        assert TOOL in {t["function"]["name"] for t in requests[0]["tools"]}
        assert followup[-2]["tool_calls"] == [call]
        assert followup[-1]["role"] == "tool" and followup[-1]["tool_call_id"] == "read-site"
        assert requests[2] == dict(requests[1], stream=False), "Retry changed the conversation"
    else:
        assert TOOL in requests[0]["messages"][0]["content"]
        assert all("tools" not in req for req in requests)
        assert all(m["role"] != "tool" and "tool_calls" not in m for m in followup)
    mode = "native tools with one empty-stream retry" if native else "text tools"
    print(f"PASS ExoLlmAI {mode}, 256k window, one workspace read and saved answer")


if __name__ == "__main__":
    with HTTPServer(("127.0.0.1", 0), Provider) as mock:
        thread = threading.Thread(target=mock.serve_forever, daemon=True)
        thread.start()
        try:
            for native in (True, False):
                with tempfile.TemporaryDirectory() as path:
                    trial(Path(sys.argv[1]).resolve(), Path(path), mock, native)
        finally:
            mock.shutdown()
            thread.join()
