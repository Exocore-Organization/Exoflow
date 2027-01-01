"""Check the terminal with a real stdio handshake and an independent dead plugin."""
import fcntl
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
import time

if sys.argv[1] == "--fixture":
    for line in sys.stdin:
        request = json.loads(line)
        if "id" not in request:
            continue
        if request["method"] == "initialize":
            result = dict(protocolVersion=request["params"]["protocolVersion"],
                          capabilities=dict(tools={}), serverInfo=dict(name="local", version="1"))
        elif request["method"] == "tools/list":
            result = dict(tools=[dict(name="test_discovery", inputSchema={"type": "object"})])
        else:
            raise AssertionError(request["method"])
        print(json.dumps(dict(jsonrpc="2.0", id=request["id"], result=result)), flush=True)
    sys.exit(0)

with tempfile.TemporaryDirectory() as workspace:
    root = Path(workspace)
    (root / "username.json").write_text('{"username":"Ada"}')
    config = dict(mcpServers=dict(
        local=dict(command=sys.executable, args=[str(Path(__file__).resolve()), "--fixture"], startup="required"),
        missing=dict(command=str(root / "no-binary"), startup="optional")))
    (root / "settings.json").write_text(json.dumps(config))
    (root / "plugins").mkdir()
    entry = dict(name="reviewer", description="Check source", version="1.2", url="http://localhost:1107/mcp")
    (root / "plugins/catalog.json").write_text(json.dumps([entry]))
    m, s = pty.openpty()
    fcntl.ioctl(s, termios.TIOCSWINSZ, struct.pack('HHHH', 32, 100, 0, 0))
    env = dict(HOME=workspace, EXOFLOW_HOME=workspace, TERM="xterm-256color", PATH=os.environ["PATH"])
    proc = subprocess.Popen([Path(sys.argv[1]).resolve()], start_new_session=True, cwd=workspace, env=env, stdin=s, stdout=s, stderr=s)

    def wait_for(needle):
        buf = b''
        end = time.monotonic() + 6
        while time.monotonic() < end:
            if select.select([m], [], [], .15)[0]:
                buf += os.read(m, 65536)
            if needle.replace(b" ", b"") in re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]|\s", b"", buf):
                return
        raise AssertionError((needle, re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]|\s", b"", buf)[-450:]))

    def step(keys, needle):
        # A modal ignores Enter for 250 ms after opening to prevent accidental approval.
        if b"\r" in keys:
            time.sleep(.33)
        os.write(m, keys)
        wait_for(needle)

    def settings():
        return json.loads((root / "settings.json").read_text())

    try:
        wait_for(b"Initializing plugins")
        wait_for(b"unavailable")
        os.write(m, b"/plugins tools local\r")
        wait_for(b"test_discovery")
        step(b"/plugins\r", b"Marketplace")
        step(b"nosuch", b"No matches")
        step(b"\x15", b"Type to search")
        step(b"\x1b[C", b"reviewer")
        step(b"\r", b"Review plugin change")
        assert "reviewer" not in settings()["mcpServers"]
        step(b"\x1b[C\r", b"Registered")
        assert settings()["mcpServers"]["reviewer"]["url"] == entry["url"]
        step(b"/plugins mcp reviewer\r", b"unchecked")
        step(b"\t", b"disabl")  # The trailing ed is unchanged from unchecked.
        assert "reviewer" in settings()["disabledMcp"]
        os.write(m, b"\x03")
        step(b"/plugins mcp remove reviewer\r", b"Remove MCP")
        os.write(m, b"\x03")
        time.sleep(.1)
        assert "reviewer" in settings()["mcpServers"]
        step(b"/plugins mcp remove reviewer\r", b"Remove MCP")
        step(b"\x1b[C\r", b"Removed MCP")
        assert "reviewer" not in settings()["mcpServers"]
        os.write(m, b"/quit\r")
        assert proc.wait(timeout=3) == 0
        print("MCP startup, discovery, optional failure, search, tabs, approval, install, toggle and removal passed")
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(m)
        os.close(s)
