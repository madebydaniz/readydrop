"""Exercise two isolated per-user installers on a disposable GitHub runner."""
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import threading
import time

import feed
from notices import HERE, output


def wait(condition, message):
    for _ in range(120):
        if condition():
            return
        time.sleep(1)
    raise RuntimeError(message)


def main():
    if os.name != 'nt' or os.environ.get('CI_RUNNER_TYPE') != 'github-hosted':
        raise RuntimeError('Disposable hosted Windows runner required')
    root = Path(tempfile.mkdtemp())
    profile = root / 'ReadyDropLab'
    dest = root / 'installed'
    pages = root / 'stage'
    tool = Path('target/candidate/sdk/WinSparkle-0.9.4/bin/winsparkle-tool.exe')
    key = root / 'isolated.key'
    public = root / 'public.txt'
    # A fixture authority for both lab binaries. Never used by the package job.
    lines = output(tool, 'generate-key', '-f', key).splitlines()
    public.write_text(next(s.split(': ', 1)[1] for s in lines if s.startswith('Public key: ')))
    server = ThreadingHTTPServer(('127.0.0.1', 0), partial(SimpleHTTPRequestHandler, directory=pages))
    build = json.loads((HERE / 'release.json').read_bytes())['build']
    for n in (build - 1, build):
        sp.run([sys.executable, '-B', HERE / 'build.py', 'target/helpers', root / str(n),
                '--test-profile', profile, '--test-build', str(n), '--public-key', public,
                '--sdk', 'target/candidate/sdk.bin', '--site', f'http://127.0.0.1:{server.server_port}'],
               check=True)
    asset = feed.stage(root / str(build), pages, 'Isolated update test', key_file=key)
    key.unlink()
    for part in ('updates', 'notes'):
        (pages / 'pages' / part).rename(pages / part)
    asset.parent.rename(pages / asset.parent.name)
    installer, = (root / str(build - 1) / 'delivery').glob('*.exe')
    flags = ['/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART']
    sp.run([installer, *flags, '/DIR=' + str(dest)], check=True)
    def installed():
        try:
            return json.loads((dest / 'runtime.json').read_bytes())['build']
        except (OSError, ValueError):
            return None
    if installed() != build - 1:
        raise RuntimeError('Baseline installation missing')
    threading.Thread(target=server.serve_forever, daemon=True).start()
    proc = sp.Popen([dest / 'readydrop.exe', '--qa-update'])
    identity = profile / 'installation-id'
    wait(identity.exists, 'Baseline startup failed')
    before = identity.read_bytes()
    wait(lambda: installed() == build, 'WinSparkle did not upgrade Inno')
    proc.wait(timeout=45)
    server.shutdown()
    if identity.read_bytes() != before:
        raise RuntimeError('Identity changed')
    print('WinSparkle verified and upgraded isolated setup', build - 1, 'to', build, flush=True)


if __name__ == '__main__':
    main()
