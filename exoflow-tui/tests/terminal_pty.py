"""Linux PTY smoke test. Pass the path to an ExoFlow binary. All state is disposable."""
import fcntl
import json
import os
from pathlib import Path
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time

exe = Path(sys.argv[1]).resolve()


def run(root, callback, args=("--convo",), *, columns=72, cwd=None):
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', 28, columns, 0, 0))
    env = dict(HOME=str(root), XDG_DATA_HOME=str(root / 'data'),
               PATH=os.environ['PATH'], TERM='xterm-256color', COLORTERM='truecolor')
    proc = subprocess.Popen([exe, *args], start_new_session=True, cwd=cwd or root, env=env, stdin=slave,
                            stdout=slave, stderr=slave)

    def step(keys=b'', expect=b''):
        if keys:
            os.write(master, keys)
        out = b''
        until = time.monotonic() + 3
        while time.monotonic() < until and select.select([master], [], [], 0.08 if out else 1)[0]:
            out += os.read(master, 65536)
        assert expect in out, (keys, expect, out[-350:])
        return out

    try:
        callback(step)
        assert proc.wait(timeout=4) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
        os.close(slave)


def first(step):
    step(expect=b'ExoFlow Setup')
    step(b'Ada\r', b'Sessions')
    time.sleep(0.3)
    step(b'\r', b'Session switched')
    step(b'/rename Verify\r')
    step(b'/checkpoint\r')
    step(b'/export\r')
    step(b'/copy\r', b'\x1b[?1000l')
    step(b'\x03', b'\x1b[?1000h')
    step(b'/new\r', b'/convo to resume')
    step(b'/convo\r', b'Verify')
    time.sleep(0.3)
    step(b'\r', b'Session switched')
    step(b'/quit\r', b'exoflow --convo legacy')


def reset(step):
    step(expect=b'Sessions')
    step(b'\x1b')
    step(b'/reset\r', b'Reset ExoFlow?')
    time.sleep(0.3)
    step(b'\r')
    step(b'/reset\r', b'Reset ExoFlow?')
    time.sleep(0.3)
    step(b'\x1b[C\r')


def full_access(step):
    step(expect=b'ExoFlow')
    step(b'/access\r', b'Full access')
    time.sleep(.34)
    step(b'\x1b[B' * 3 + b'\r', b'This run only')
    assert b'Run background command?' not in step(b'/cshell start printf allowed42\r')
    time.sleep(.4)
    step(b'/cshell\r', b'Completed (0)')
    time.sleep(.31)
    step(b'\r', b'allowed42')
    step(b'\x1b')
    step(b'/quit\r')


def jobs(step):
    step(expect=b'ExoFlow')
    step(b'/cshell start printf hello42\r', b'Run background command?')
    time.sleep(.34)
    step(b'\x1b[B\r')
    time.sleep(.4)
    step(b'/cshell\r', b'Completed (0)')
    time.sleep(.31)
    step(b'\r',b'hello42')
    step(b'\x1b')
    step(b'/quit\r')


with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    data = root / 'exocore/exoflow'
    xdg = root / 'data/exocore/exoflow'
    (xdg / 'memory').mkdir(parents=True)
    (xdg / 'memory/user.md').write_text('private test')
    (xdg / 'prompt-history.json').write_text('["older"]')
    (root / 'exoflow/sessions').mkdir(parents=True)
    (root / 'exoflow/username.json').write_text('{"username":"    "}')
    (root / 'exoflow/sessions/legacy.json').write_text(json.dumps(dict(
        id='legacy', model='chatgpt-free', updated_at='0', cwd=str(root),
        title='Smoke test', messages=[dict(role='user', content='Previous prompt')])) )
    run(root, first)
    assert (data / 'memory/user.md').read_text() == 'private test'
    assert json.loads((data / 'prompt-history.json').read_text()) == ['older']
    assert data.stat().st_mode & 0o077 == 0
    assert json.loads((data / 'username.json').read_text())['username'] == 'Ada'
    assert json.loads((data / 'sessions/legacy.json').read_text())['title'] == 'Verify'
    assert len(list((data / 'exports').glob('*.json'))) == 1
    assert len(list((data / 'checkpoints').glob('*.json'))) == 1
    (data / 'outside.txt').write_text('keep')
    run(root, full_access, ())
    # New process must ask again after temporary Full access.
    run(root, jobs, ())
    run(root, reset)
    assert not (data / 'username.json').exists()
    assert not list(data.rglob('*.json'))
    assert (data / 'outside.txt').read_text() == 'keep'
    run(root, lambda step: (step(expect=b'ExoFlow Setup'), step(b'\x1b')))
    print('PTY onboarding, migration, restore, rename, export, checkpoint, copy, background shell, reset and relaunch passed')


# A missing credential ends provider setup before HTTP. Local folder inspection
# and the permission prompt must work even with the provider offline.
with tempfile.TemporaryDirectory() as directory:
    base = Path(directory)
    root = base / 'project'
    data = root / 'exocore/exoflow'
    data.mkdir(parents=True)
    (data / 'username.json').write_text('{"username":"Ada"}')
    (data / 'providers.json').write_text(json.dumps([dict(
        name='offline', endpoint='https://example.invalid/chat', protocol='chat',
        key_env='EXOFLOW_OFFLINE_TEST', model='offline', tools=True)]))
    folder = base / 'skills-main'
    folder.mkdir()
    (folder / 'note.txt').write_text('disposable evidence')
    (folder / '.env').write_text('excluded content')

    def inspect(step):
        step(expect=b'ExoFlow')
        step(b'@exo', b'exomotion')
        step(b'\r')
        step(b'\x15')
        step(b'can you read')
        step(b'\x1b[200~' + bytes(folder) + b'\x1b[201~')
        step(b'\r', b'Allow this action?')
        result = step(b'y')
        # A missing custom credential now prompts during the first POST.
        if b'API key' not in result:
            result += step(expect=b'API key')
        result += step(b'\x1b')
        assert b'Explor' in result, result[-400:]
        assert b'excluded content' not in result
        step(b'/quit\r', b'exoflow --convo')

    run(root, inspect, ('--model', 'custom/offline'))
    history = json.loads((data / 'prompt-history.json').read_text())
    assert history == [f'can you read {folder}'], history
    def current_folder(step):
        step(expect=b'ExoFlow')
        result = step(b'can you read all\r')
        if b'API key' not in result:
            result += step(expect=b'API key')
        result += step(b'\x1b')
        assert b'Allow this action?' not in result
        assert b'Explor' in result, result[-400:]
        assert b'excluded content' not in result
        step(b'/quit\r', b'exoflow --convo')

    run(root, current_folder, ('--model', 'custom/offline'), columns=53, cwd=folder)
    print('PTY mention completion, folder drop, permission and offline SDK read passed')


# Missing environment credentials and a restored session-auth profile both
# prompt before a network request. The synthetic secret must stay off-screen.
with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    data = root / 'exocore/exoflow'
    data.mkdir(parents=True)
    (data / 'username.json').write_text('{"username":"Ada"}')
    (data / 'providers.json').write_text(json.dumps([dict(
        name='exollmai-test', endpoint='http://127.0.0.1:20087/v1/chat/completions',
        protocol='chat', model='offline', session_auth=True), dict(
        name='exollmai-env', endpoint='http://127.0.0.1:20087/v1/chat/completions',
        protocol='chat', model='env', key_env='EXOFLOW_MISSING_TEST')]))
    secret = b'pty-fake-credential'

    def login(step):
        step(expect=b'ExoFlow')
        step(b'/models add team chat https://team.invalid/v1/chat/completions coding tools\r', b'API key')
        result = step(b'\x1b[200~' + secret + b'\x1b[201~', '•••'.encode())
        assert secret not in result
        step(b'\x1b')
        step(b'/models exollmai http://127.0.0.1:20087 EXOFLOW_MISSING_TEST\r', b'API key')
        result = step(b'\x1b[200~' + secret + b'\x1b[201~', '•••'.encode())
        assert secret not in result
        step(b'\x1b')
        step(b'keep my draft\r', b'connect & send')
        assert secret not in step(secret)
        step(b'\x03', b'keep my draft')
        step(b'\x15')
        step(b'/quit\r')

    for profile in ['custom/exollmai-test', 'custom/exollmai-env']:
        run(root, login, ('--model', profile))
    assert not (root / 'exocore/exFlow/credentials.json').exists()
    for file in (root / 'exocore').rglob('*'):
        if file.is_file():
            assert secret not in file.read_bytes(), file
    print('PTY masked ExoLlmAI login, paste, restart, cancellation and credential isolation passed')


with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    config = root / 'exocore/exoflow'
    providers = root / 'exocore/exFlow'
    config.mkdir(parents=True, mode=0o700)
    providers.mkdir(mode=0o700)
    (config / 'username.json').write_text('{"username":"Ada"}')
    (providers / 'exollmai-servers.json').write_text('["https://saved.invalid/inference"]')
    (providers / 'unrelated.txt').write_text('keep')

    def saved_servers(step):
        step(expect=b'ExoFlow')
        step(b'/models\r', b'ExoLlmAI')
        time.sleep(.35)
        step(b'\x1b[B\r', b'saved.invalid')
        step(b'\x1b')
        step(b'/quit\r')

    run(root, saved_servers, ())
    run(root, reset)
    assert not (providers / 'exollmai-servers.json').exists()
    assert (providers / 'unrelated.txt').read_text() == 'keep'
    print('PTY saved ExoLlmAI URL menu and scoped reset passed')


with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    data = root / 'exocore/exoflow'
    providers = root / 'exocore/exFlow'
    (data / 'sessions').mkdir(parents=True)
    providers.mkdir(mode=0o700)
    (data / 'username.json').write_text('{"username":"Ada"}')
    # Either part of the query by itself would select a different first row.
    models = [('first', 'orbit-v1'), ('second', 'cometbit-v2'), ('lumen', 'orbit-v2')]
    (providers / 'providers.json').write_text(json.dumps([
        dict(name=name, model=model, protocol='chat', key_env='EXOFLOW_MISSING_TEST',
             endpoint='https://example.invalid/v1/chat/completions')
        for name, model in models
    ]))
    session = data / 'sessions/choose.json'
    session.write_text(json.dumps(dict(
        id='choose', model='custom/first', updated_at='0', cwd=str(root),
        title='Model switch', messages=[dict(role='user', content='Keep this prompt')])))

    def choose_model(step):
        step(expect=b'Keep this prompt')
        step(b'/models\r', b'Search models')
        step(b'zzzzz', b'No matches')
        time.sleep(.30)
        step(b'\r')  # An empty result must leave the picker open.
        step(b'\x15OR')
        step(b'\x1b[200~bit-v2\x1b[201~')
        step(b'\r', b'Switched to')
        step(b'/quit\r')

    def verify_model(step):
        first_frame = step()
        assert b'lumen' in first_frame or b'orbit-v2' in first_frame, first_frame[-400:]
        step(b'/quit\r')

    run(root, choose_model, ('--convo', 'choose'), columns=38)
    for path in (data / 'settings.json', session):
        assert json.loads(path.read_text())['model'] == 'custom/lumen', path
    assert json.loads(session.read_text())['messages'][0]['content'] == 'Keep this prompt'
    run(root, verify_model, (), columns=38)
    run(root, verify_model, ('--convo', 'choose'), columns=38)
    print('PTY narrow model search, paste, selection, restart and conversation restore passed')


# The free profile can be configured offline. No prompt is submitted.
with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    data = root / 'exocore/exoflow'
    data.mkdir(parents=True)
    (data / 'username.json').write_text('{"username":"Ada"}')

    def turn_off(step):
        step(expect=b'Thinking')
        step(b'/thinking\r', b'Off')
        time.sleep(.30)
        step(b'\x1b[B')
        step(b'\r', b'Thinking off')
        step(b'/quit\r')

    def turn_on(step):
        assert b'Thinking' not in step(expect=b'DeepSeek - Free')
        step(b'/thinking on\r', b'Thinking on')
        step(b'/quit\r')

    for callback, expected in [(turn_off, False), (turn_on, True)]:
        run(root, callback, ('--model', 'deepseek-free'), columns=38)
        saved = json.loads((data / 'settings.json').read_text())
        assert saved['thinking'] == {'deepseek-free': expected}
    print('PTY Exocore Thinking menu, toggle and restart passed')
