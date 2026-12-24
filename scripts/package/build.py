"""Build the native internal package and a separate matching test harness."""
import argparse
import json
import os
from pathlib import Path
import platform
import shutil
import sys
import tomllib

import layout
from layout import MAC, WIN, run
import notices
from notices import SUFFIX, digest, output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('helpers', type=Path, help='directory containing video-runtime and sources')
    parser.add_argument('destination', type=Path, help='new package build directory')
    parser.add_argument('--qa', action='store_true', help='also build the separate verification tests')
    args = parser.parse_args()
    target = {'darwin': 'macos-arm64', 'linux': 'linux-x64', 'win32': 'windows-x64'}[sys.platform]
    if platform.machine().lower() not in (['arm64'] if MAC else ['amd64', 'x86_64']):
        raise SystemExit('Unsupported package architecture')
    revision = output('git', 'rev-parse', 'HEAD')
    if output('git', 'status', '--porcelain', '--untracked-files=no'):
        raise SystemExit('Tracked changes would not match the candidate revision')
    if output('git', 'rev-parse', '--is-shallow-repository') != 'false':
        raise SystemExit('Fetch the complete history for a stable build number')
    build = int(output('git', 'rev-list', '--count', 'HEAD'))
    version = tomllib.loads(Path('Cargo.toml').read_text())['package']['version']
    os.environ['RD_BUILD'] = revision[:7]
    os.environ['CARGO_TARGET_DIR'] = str(Path('target').resolve())
    work = args.destination.resolve()
    work.mkdir(parents=True, exist_ok=False)
    dest = work / 'delivery'
    dest.mkdir()
    folder = work / 'layout'
    name = f'ReadyDrop-{version}-{build}-{revision[:7]}-{target}'
    if MAC:
        app = folder / 'ReadyDrop.app'
        root = app / 'Contents/Resources'
        exe = app / 'Contents/MacOS/readydrop'
    else:
        root = folder if WIN else folder / 'opt/readydrop'
        exe = root / ('readydrop' + SUFFIX)
    exe.parent.mkdir(parents=True)
    root.mkdir(exist_ok=True)
    compile_args = ['cargo', 'rustc', '--release', '--locked', '--bin', 'readydrop']
    binaries = Path('target')
    if WIN:
        host = 'x86_64-pc-windows-msvc'
        os.environ['CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS'] = '-C target-feature=+crt-static'
        compile_args.extend(['--target', host])
        binaries = binaries / host
        compile_args.extend(['--', '-C', 'link-arg=' + str(layout.windows_resource(work))])
    run(*compile_args)
    shutil.copy(binaries / 'release' / exe.name, exe)
    if WIN:
        del os.environ['CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS']
    run('node', 'scripts/prepare-ocr.mjs', root / 'ocr-runtime')
    shutil.copytree(args.helpers / 'video-runtime', root / 'video-runtime')
    for binary in ['video-runtime/ffmpeg', 'video-runtime/ffprobe', 'ocr-runtime/node']:
        layout.sign(root / (binary + SUFFIX), node=binary.endswith('/node'))
    if WIN:
        layout.sign(exe)
    notices.write(root, exe, args.helpers, dest, revision, version, build)
    if MAC:
        artifact = layout.mac(work, app, dest, name, version, build, revision)
    elif WIN:
        artifact = layout.windows(work, root, dest, name, version, build)
    else:
        artifact = layout.linux(folder, dest, name, version, build)
    (dest / 'SHA256SUMS').write_text(''.join(f'{digest(f)}  {f.name}\n' for f in sorted(dest.iterdir())),
                                    encoding='ascii', newline='\n')
    print(artifact.name, artifact.stat().st_size, digest(artifact))
    if args.qa:
        qa = work / 'qa'
        qa.mkdir()
        stream = output('cargo', 'test', '--locked', '--lib', '--no-run', '--message-format=json')
        binary, = [item['executable'] for item in map(json.loads, stream.splitlines())
                   if item.get('executable') and item['target']['name'] == 'readydrop']
        shutil.copy(binary, qa / ('rd-package-check' + SUFFIX))
        shutil.copytree('tests/ocr', qa / 'fixtures')
        shutil.copyfile(layout.HERE / 'smoke.py', qa / 'smoke.py')


if __name__ == '__main__':
    main()
