"""Bind the immutable delivery directory to the validation run and the native target."""
import hashlib
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tarfile
import tempfile

from notices import digest
from targets import native

ROOT = Path('target')
STAMP = ROOT / 'validation.json'


def helpers(path, expected, target):
    if target != native() or digest(path) != expected:
        raise ValueError('Wrong helper cache or digest')
    with tarfile.open(path) as archive:
        with archive.extractfile('target.txt') as label:
            if label.read().decode().strip() != target:
                raise ValueError('Cross-target cache')


def check(directory, target, sha):
    manifest = json.loads((directory / 'runtime.json').read_bytes())
    if (manifest['revision'] != sha or manifest['update']['target'] != target
            or manifest['update']['channel'] != 'internal' or manifest['update']['lab']):
        raise ValueError('Wrong source, target or channel')
    if (directory / 'SHA256SUMS').is_symlink():
        raise ValueError('Invalid checksum manifest')
    sums = {}
    for line in (directory / 'SHA256SUMS').read_text().splitlines():
        value, name = line.split('  ', 1)
        if name in sums:
            raise ValueError('Duplicate manifest entry')
        sums[name] = value
    files = {f.name: digest(f) for f in directory.iterdir() if f.name != 'SHA256SUMS'
             and f.is_file() and not f.is_symlink()}
    if not {'Video-Sources.zip', 'THIRD_PARTY_NOTICES.txt', 'runtime.json'} <= files.keys():
        raise ValueError('Missing source or notice evidence')
    if sums != files or len(files) + 1 != len(list(directory.iterdir())):
        raise ValueError('Delivery digest mismatch')
    suffix = {'darwin': '.dmg', 'win32': '.exe', 'linux': '.deb'}[sys.platform]
    package, = [name for name in files if name.endswith(suffix)]
    print(package, files[package], flush=True)
    return dict(build=manifest['build'], files=files, manifest=digest(directory / 'SHA256SUMS'))


def snapshot(root):
    sha = os.environ['GITHUB_SHA']
    target = os.environ['RD_TARGET']
    if target != native() or sp.check_output(['git', 'rev-parse', 'HEAD'], text=True).strip() != sha:
        raise ValueError('Wrong build host or revision')
    data = {n: check(root / n / 'delivery', target, sha) for n in ('baseline', 'candidate')}
    if data['baseline']['build'] >= data['candidate']['build']:
        raise ValueError('Baseline is not older')
    data.update(sha=sha, target=target, run=os.environ['GITHUB_RUN_ID'], attempt=os.environ['GITHUB_RUN_ATTEMPT'])
    return json.dumps(data, sort_keys=True)


def seal():
    if STAMP.read_text() != snapshot(ROOT):
        raise ValueError('Installer changed after validation')
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / 'validated.tar'
        with tarfile.open(path, 'w') as archive:
            for n in ('baseline', 'candidate'):
                archive.add(ROOT / n / 'delivery', arcname=n)
            archive.add(STAMP, arcname=STAMP.name)
            if sys.platform == 'linux':
                archive.add(ROOT / 'repository', arcname='repository')
                archive.add('scripts/install/install.sh', arcname='install.sh')
        with tarfile.open(path) as archive:
            for n in ('baseline', 'candidate'):
                for name, value in json.loads(STAMP.read_text())[n]['files'].items():
                    with archive.extractfile(n + '/' + name) as f:
                        if hashlib.file_digest(f, 'sha256').hexdigest() != value:
                            raise ValueError('Archive differs from validated installer')
        sp.run(['age', '-r', os.environ['TRANSPORT'], '-o', 'validated.tar.age', path], check=True)
    print('Ciphertext SHA256', digest(Path('validated.tar.age')))


if __name__ == '__main__':
    action, = sys.argv[1:]
    if action == 'helpers':
        helpers(ROOT / 'helpers.tar', os.environ['EXPECTED'], os.environ['RD_TARGET'])
    elif action == 'record':
        with STAMP.open('x') as out:
            out.write(snapshot(ROOT))
    elif action == 'check':
        if snapshot(ROOT) != STAMP.read_text():
            raise ValueError('Changed delivery')
    elif action == 'seal':
        seal()
    else:
        raise ValueError('Unknown action')
