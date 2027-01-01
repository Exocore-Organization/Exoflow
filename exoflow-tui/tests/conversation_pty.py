"""Restore recorded tools and exercise real SGR clicks without a network or shell."""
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


def exercise(root, color):
    data = root / 'exocore/exoflow'
    (data / 'sessions').mkdir(parents=True)
    (data / 'username.json').write_text('{"username":"Ada"}')
    calls = [dict(id=str(i), type='function', function=dict(
        name='shell-exocore', arguments=json.dumps(dict(command=f'touch forbidden-{i}'))))
        for i in range(20)]
    history = [dict(role='user', content='Review logs'),
               dict(role='assistant', content='', tool_calls=calls)]
    history.extend(dict(role='tool', tool_call_id=str(i), content=f'log-entry-{i}')
                   for i in reversed(range(20)))
    session = data / 'sessions/check.json'
    session.write_text(json.dumps(dict(id='check', model='deepseek-free', updated_at='0',
                                       cwd=str(root), title='Review', messages=history)))
    env = dict(HOME=str(root), PATH=os.environ['PATH'], TERM='xterm-256color',
               XDG_DATA_HOME=str(root / 'data'))
    env.update(color)
    master, slave = pty.openpty()

    def resize(cols):
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', 50, cols, 0, 0))

    resize(80)
    proc = subprocess.Popen([Path(sys.argv[1]).resolve(), '--session', 'check'], env=env,
                            cwd=root, start_new_session=True, stdin=slave, stdout=slave, stderr=slave)

    def step(keys=b'', expected=b''):
        if keys:
            os.write(master, keys)
        data = b''
        until = time.monotonic() + 4
        while time.monotonic() < until:
            if select.select([master], [], [], .1)[0]:
                data += os.read(master, 65536)
            elif data and expected in clean(data):
                return data
        raise AssertionError((keys, expected, clean(data)[-420:]))

    def clean(data):
        return re.sub(rb'\x1b\[[0-?]*[ -/]*[@-~]|\s', b'', data)

    def summary_y(data):
        # Ratatui positions the cursor using 1-based coordinates.
        rows = {}
        y = 1
        for segment in re.split(rb'(\x1b\[\d+;\d+H)', data):
            pos = re.fullmatch(rb'\x1b\[(\d+);\d+H', segment)
            if pos:
                y = int(pos[1])
            else:
                rows[y] = rows.get(y, b'') + clean(segment)
                if b'Ran20commands' in rows[y]:
                    return y
        raise AssertionError(clean(data)[-640:])

    def click(y, x):
        return f'\x1b[<0;{x};{y}M\x1b[<0;{x};{y}m'.encode()

    try:
        first = step(expected=b'Ran20commands')
        assert b'forbidden' not in first and b'log-entry' not in first
        y = summary_y(first)
        opened = step(click(y, 78), b'forbidden-0')
        assert b'log-entry' not in opened
        step(click(y + 1, 79), b'log-entry-0')
        step(click(y, 1))
        step(click(y, 77), b'log-entry-0')
        resize(40)
        os.kill(proc.pid, signal.SIGWINCH)
        y = summary_y(step(expected=b'Ran20commands'))
        step(click(y + 1, 39))
        step(click(y + 1, 1), b'log-entry-0')
        step(b'\x0f')
        step(b'\x1b[C\t\r', b'forbidden-0')
        step(b'\x1b')
        step(b'/quit\r', b'exoflow--convo')
        assert proc.wait(timeout=4) == 0
        assert not list(root.glob('forbidden-*'))
        assert json.loads(session.read_text())['messages'] == history
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
        os.close(slave)


for mode in (dict(NO_COLOR='1'), dict(TERM='xterm'), {}, dict(COLORTERM='truecolor')):
    with tempfile.TemporaryDirectory() as tmp:
        exercise(Path(tmp), mode)
print('Conversation PTY passed in mono, 16-color, 256-color and true color')
