"""Acquire and verify the corresponding source set before running build tools."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import sys

here = Path(__file__).resolve().parent
root = Path(sys.argv[1]).resolve()
sources = root / 'sources'
sources.mkdir(parents=True, exist_ok=True)
for path in ('sources.json', 'sources.py', 'video.sh'):
    if here != sources:
        shutil.copyfile(here / path, sources / path)
for item in json.loads((here / 'sources.json').read_text()):
    name = item['name']
    archive = sources / (name + '.tar')
    if not archive.exists():
        subprocess.run(['curl', '--proto', '=https', '--proto-redir', '=https', '-fLsS',
                        '--retry', '3', '--max-time', '240', item['url'], '-o', archive], check=True)
    if hashlib.sha256(archive.read_bytes()).hexdigest() != item['sha256']:
        raise SystemExit('Unexpected checksum: ' + name)
    folder = root / 'src' / name
    folder.mkdir(parents=True, exist_ok=True)
    subprocess.run(['tar', '-xf', archive, '--strip-components=1', '-C', folder], check=True)
    licenses = root / 'video-runtime' / 'licenses' / name
    licenses.mkdir(parents=True, exist_ok=True)
    for path in folder.iterdir():
        if path.is_file() and path.name.startswith(('COPYING', 'LICENSE', 'PATENTS', 'AUTHORS', 'NOTICE')):
            shutil.copyfile(path, licenses / path.name)
    if not list(licenses.iterdir()):
        raise SystemExit('Missing license: ' + name)

# x265 4.1 requests two policy modes removed in CMake 4.
config = root / 'src/x265/source/CMakeLists.txt'
config.write_text(config.read_text().replace('CMP0025 OLD', 'CMP0025 NEW')
                  .replace('CMP0054 OLD', 'CMP0054 NEW'))
