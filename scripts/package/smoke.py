"""Run beside the QA binary, outside the checkout. Never write into the installed package."""
import argparse
import hashlib
import json
import os
import platform
from pathlib import Path
import shutil
import subprocess as sp
import sys
import tempfile
import time

MAC = sys.platform == 'darwin'
WIN = os.name == 'nt'
SUFFIX = '.exe' if WIN else ''
QA = Path(__file__).resolve().parent
FILTERS = [
    'markdown_installed_documents',
    'resize_current', 'live_video_defaults_drive_preview', 'codecs_and_size',
    'rejects_bigger_copies', 'seed_model_recognizes', 'stop_a_live_child',
    'second_publication_failure_or_cancel', 'removal_survives_restart',
    'about_copies_the_stored_installation_id', 'empty_startup_seeds_locale_once',
]


def check(condition, message):
    if not condition:
        raise RuntimeError(message)
    print('PASS', message, flush=True)


def isolated(home):
    env = {k: v for k, v in os.environ.items()
           if not k.startswith(('READYDROP_', 'RD_', 'NODE_', 'DYLD_', 'LD_', 'CARGO_'))}
    env.update(HOME=str(home), PATH=r'C:\Windows\System32;C:\Windows' if WIN else '/usr/bin:/bin')
    if MAC:
        env['CFFIXED_USER_HOME'] = str(home)
    if not MAC and not WIN:
        env['XDG_DATA_HOME'] = str(home / '.local/share')
        env['XDG_CONFIG_HOME'] = str(home / '.config')
    check(not any(shutil.which(x, path=env['PATH']) for x in ('ffmpeg', 'ffprobe', 'node', 'cargo')),
          'No PATH engines or Cargo and no ReadyDrop overrides')
    return env


def start(exe, work, env, existing):
    # Only for a fresh disposable runner. A real Windows Known Folder ignores HOME.
    if WIN:
        if os.getenv('CI_RUNNER_TYPE') != 'github-hosted':
            raise SystemExit('Use a disposable hosted runner for the Windows launch test')
        folder = Path(os.environ['LOCALAPPDATA'])
    else:
        folder = Path(env['XDG_DATA_HOME'])
    profile = folder / 'ReadyDrop'
    if existing:
        previous = (profile / 'installation-id').read_text().strip()
    else:
        check(not profile.exists(), 'Empty launch profile')
        previous = None
    for _ in range(2):
        app = sp.Popen([exe], cwd=work, env=env)
        try:
            identity = profile / 'installation-id'
            for _ in range(100):
                if identity.exists() or app.poll() is not None:
                    break
                time.sleep(.1)
            time.sleep(3)
            check(app.poll() is None and identity.exists(), 'First process alive with installation ID')
            value = identity.read_text().strip()
            check(len(value) == 10 and set(value) <= set('0123456789ABCDEFGHJKMNPQRSTVWXYZ')
                  and previous in (None, value), 'Ten-character installation ID stable')
            previous = value
            sp.run([exe], cwd=work, env=env, timeout=15, check=True)
            check(app.poll() is None, 'Second process exited, original still alive')
            if not WIN:
                windows = sp.check_output(['xdotool', 'search', '--sync', '--onlyvisible', '--pid', str(app.pid)], env=env, timeout=30)
                check(bool(windows.strip()), 'Visible X11 application window')
            else:
                command = f'(Get-Process -Id {app.pid}).MainWindowHandle'
                handle = sp.check_output([r'C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe',
                                          '-NoProfile', '-Command', command], text=True)
                print('Win32 main window handle', handle.strip())
        finally:
            if app.poll() is None:
                app.terminate()
            app.wait(timeout=20)


def verify(root):
    data = json.loads((root / 'runtime.json').read_text(encoding='utf-8'))
    print('Verifying', data['revision'], data['arch'], root)
    if data['os'] != sys.platform or data['arch'] != platform.machine():
        raise ValueError('Runtime manifest is for another platform')
    helpers = {'ocr-runtime/node' + SUFFIX, 'video-runtime/ffmpeg' + SUFFIX,
               'video-runtime/ffprobe' + SUFFIX}
    required = helpers | {'ocr-runtime/' + name for name in (
        'pdfium.cjs', 'pdfium.wasm', 'tesseract-core-simd-lstm.cjs',
        'tesseract-core-simd-lstm.wasm', 'eng.traineddata', 'deu.traineddata', 'fas.traineddata')}
    missing = required.difference(data['files'])
    if missing:
        raise ValueError(f'Missing runtime entries {sorted(missing)}')
    for name, sha in data['files'].items():
        if name in helpers and not os.access(root / name, os.X_OK):
            raise ValueError(f'Cannot execute {name}')
        path = (root / name).resolve()
        check_path = path.is_relative_to(root) and path.is_file()
        if not check_path or hashlib.sha256(path.read_bytes()).hexdigest() != sha:
            raise ValueError(f'Unexpected installed file {name}')
    check(True, f"Verified {len(data['files'])} installed resources")


def engine(root, work, env, online):
    here = work / 'QA ü' / 'Contents' / 'MacOS' if MAC else work / 'QA ü'
    here.mkdir(parents=True)
    test = here / ('rd-package-check' + SUFFIX)
    shutil.copy(QA / test.name, test)
    shutil.copytree(QA / 'fixtures', here / 'fixtures')
    base = here.parent / 'Resources' if MAC else here
    base.mkdir(exist_ok=True)
    shutil.copyfile(root / 'runtime.json', base / 'runtime.json')
    links = []
    for name in ('ocr-runtime', 'video-runtime'):
        path = base / name
        if WIN:
            sp.run(['cmd.exe', '/d', '/c', 'mklink', '/J', path, root / name], check=True)
        else:
            path.symlink_to(root / name, target_is_directory=True)
        links.append(path)
        print('Resolved runtime', path, '->', path.resolve(), flush=True)
        check(path.resolve() == (root / name).resolve(), 'Using installed ' + name)
    try:
        # These flags make unavailable engines fail the test instead of skipping.
        env = dict(env, RD_OCR_TEST='1', RD_VIDEO_TEST='1')
        flags = ['--nocapture', '--test-threads=1']
        cases = ['french_profile_download_and_offline_worker'] if online else FILTERS
        if online:
            flags.append('--ignored')
        tests = sp.check_output([test, '--list'], cwd=work, env=env).decode()
        for case in cases:
            if not any(case in line for line in tests.splitlines()):
                raise ValueError('Missing test ' + case)
        sp.run([test, *flags, *cases], cwd=work, env=env, check=True, timeout=420)
        if online:
            sp.run([test, *flags, 'package_french_offline_after_restart'],
                   cwd=work, env=env, check=True, timeout=90)
            return
    finally:
        for path in links:
            if WIN:
                path.rmdir()
            else:
                path.unlink()
    broken = base / 'video-runtime'
    broken.mkdir()
    (broken / ('ffprobe' + SUFFIX)).write_bytes(b'broken helper')
    shutil.copy(root / 'video-runtime' / ('ffmpeg' + SUFFIX), broken)
    sp.run([test, *flags, '--ignored', 'damaged_helper_is_unavailable'],
           cwd=work, env=env, check=True, timeout=30)
    verify(root)


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('resources', type=Path)
    parser.add_argument('--launch', action='store_true')
    parser.add_argument('--existing', action='store_true')
    parser.add_argument('--online-language', action='store_true')
    args = parser.parse_args()
    root = args.resources.resolve()
    verify(root)
    with tempfile.TemporaryDirectory(prefix='ReadyDrop QA ') as name:
        work = Path(name)
        env = isolated(work)
        if args.launch:
            if MAC:
                raise SystemExit('Use Finder/LaunchServices for the macOS launch test')
            start(root / ('readydrop' + SUFFIX), work, env, args.existing)
        engine(root, work, env, args.online_language)
