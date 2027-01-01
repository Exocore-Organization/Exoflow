"""Local Linux PTY timings. Each sample uses a fresh disposable profile."""
import fcntl
import json
import os
from pathlib import Path
import pty
import select
import statistics
import struct
import subprocess
import sys
import tempfile
import termios
import time


def run(exe):
    with tempfile.TemporaryDirectory() as directory:
        data = Path(directory) / "state"
        data.mkdir(mode=0o700)
        (data / "username.json").write_text(json.dumps({"username": "Alex"}))
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 32, 100, 0, 0))
        env = dict(HOME=directory, EXOFLOW_HOME=str(data), PATH=os.environ["PATH"],
                   TERM="xterm-256color", COLORTERM="truecolor")
        start = time.perf_counter()
        proc = subprocess.Popen([exe], start_new_session=True, cwd=directory, env=env, stdin=slave,
                                stdout=slave, stderr=slave)
        root = Path("/proc") / str(proc.pid)

        def ticks():
            return sum(map(int, (root / "stat").read_text().split()[13:15]))

        def drain(marker=b""):
            result = bytearray()
            deadline = time.perf_counter() + 4
            while time.perf_counter() < deadline:
                timeout = 0.003 if marker in result else 0.1
                if select.select([master], [], [], timeout)[0]:
                    result.extend(os.read(master, 65536))
                elif marker in result:
                    return
            raise RuntimeError("The terminal did not finish drawing")

        try:
            drain(b"ExoFlow")
            startup = (time.perf_counter() - start) * 1000
            before = ticks()
            start = time.perf_counter()
            time.sleep(1)
            cpu = (ticks() - before) * 100 / os.sysconf("SC_CLK_TCK") / (time.perf_counter() - start)
            status = (root / "status").read_text()
            rss = int(status.split("VmRSS:")[1].split()[0])
            peak = int(status.split("VmHWM:")[1].split()[0])
            drain()
            start = time.perf_counter()
            os.write(master, b"/")
            if not select.select([master], [], [], 1)[0]:
                raise RuntimeError("No input redraw")
            latency = (time.perf_counter() - start) * 1000
            drain()
            os.write(master, b"\x15\x03\x03")
            proc.wait(timeout=3)
            return dict(startup_ms=startup, idle_rss_kib=rss, idle_peak_kib=peak,
                        idle_cpu_pct=cpu, slash_output_ms=latency)
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
            os.close(master)
            os.close(slave)


if __name__ == "__main__":
    for binary in sys.argv[1:]:
        path = Path(binary).resolve()
        samples = [run(path) for _ in range(3)]
        median = {k: round(statistics.median(s[k] for s in samples), 3) for k in samples[0]}
        print(json.dumps(dict(executable=path.name, bytes=path.stat().st_size, median=median,
                              samples=samples)), flush=True)
