"""Destructive installation exercises are confined to disposable hosted runners."""
import json
import os
from pathlib import Path
import plistlib
import subprocess as sp
import sys
import time

from notices import digest
from layout import MAC, WIN, run

QA = Path('target/candidate/qa').resolve()


def mac(phase):
    from finder import volume, verify
    temp = Path(os.environ['RUNNER_TEMP'])
    app = temp / 'QA ü' / 'ReadyDrop.app'
    profile = Path.home() / 'Library/Application Support/ReadyDrop'
    identity = profile / 'installation-id'
    kind = 'baseline' if phase == 'install' else 'candidate'
    delivery = Path('target') / kind / 'delivery'
    image, = delivery.glob('*.dmg')
    root = temp / 'rd-disk'
    if phase == 'install' and (profile.exists() or app.exists()):
        raise RuntimeError('Expected an empty app and profile')
    before = digest(identity) if phase == 'upgrade' else None
    with volume(image, root, '-readonly'):
        verify(root)
        if app.exists():
            app.rename(temp / 'prior.app')
        run('ditto', root / 'ReadyDrop.app', app)
    run('codesign', '--verify', '--deep', '--strict', app)
    config = plistlib.loads((app / 'Contents/Info.plist').read_bytes())
    version = json.loads((delivery / 'runtime.json').read_bytes())['build']
    if int(config['CFBundleVersion']) != version:
        raise ValueError('Wrong installed version')
    process = sp.Popen([app / 'Contents/MacOS/readydrop'], cwd=temp)
    try:
        for _ in range(150):
            if identity.exists() or process.poll() is not None:
                break
            time.sleep(.1)
        time.sleep(3)
        if process.poll() is not None or not identity.is_file() or (before and digest(identity) != before):
            raise RuntimeError('Startup or identity preservation failed')
    finally:
        if process.poll() is None:
            process.terminate()
        process.wait(timeout=20)
    if phase == 'upgrade':
        for args in ([], ['--online-language']):
            run(sys.executable, QA / 'smoke.py', app / 'Contents/Resources', *args, cwd=temp)


def linux(phase):
    if phase == 'install':
        run('docker', 'build', '-f', '.github/scripts/installed.Dockerfile',
            '-t', 'installed', 'target/candidate')
        run('docker', 'run', '--rm', '--network', 'none', 'installed')
    else:
        run('bash', '.github/scripts/test-apt.sh')
        run('docker', 'run', '--rm', 'installed', 'python3', '/tmp/ReadyDropQA/smoke.py',
            '/opt/readydrop', '--online-language')


if __name__ == '__main__':
    if os.environ.get('CI_RUNNER_TYPE') != 'github-hosted' or os.environ.get('GITHUB_ACTIONS') != 'true':
        raise SystemExit('Hosted CI only')
    phase, = sys.argv[1:]
    if phase not in ('install', 'upgrade'):
        raise ValueError(phase)
    if MAC:
        mac(phase)
    elif WIN:
        if phase == 'install':
            run('pwsh', '-NoProfile', '-File', '.github/scripts/installed.ps1')
        else:
            run(sys.executable, '-B', 'scripts/package/test_windows.py')
    else:
        linux(phase)
