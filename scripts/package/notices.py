"""Record the exact binaries, source inputs and notices shipped in a layout."""
import hashlib
import json
from pathlib import Path
import platform
import re
import shutil
import stat
import subprocess
import sys
import zipfile

HERE = Path(__file__).resolve().parent
WIN = sys.platform == 'win32'
SUFFIX = '.exe' if WIN else ''


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def output(*args):
    return subprocess.check_output(args, text=True, encoding='utf-8', errors='replace').strip()


def linked(info):
    return stat.S_ISLNK(info.st_mode) or bool(
        getattr(info, 'st_file_attributes', 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT)


def local_file(folder, name):
    """Check each component before opening a file in the immutable crate cache."""
    if not name:
        return None
    relative = Path(name)
    if relative.is_absolute():
        try:
            relative = relative.relative_to(folder)
        except ValueError:
            return None
    if relative.anchor or not relative.parts or '..' in relative.parts:
        return None
    path = folder
    for part in relative.parts:
        if part.endswith(('.', ' ')) or re.search(r'[\\:\x00-\x1f]', part):
            return None
        path /= part
        try:
            info = path.lstat()
        except (FileNotFoundError, NotADirectoryError):
            return None
        if linked(info):
            return None
    return path if stat.S_ISREG(info.st_mode) else None


def crate_files(package, supplement, hashes):
    folder = Path(package['manifest_path']).parent
    if linked(folder.lstat()):
        raise ValueError(f"Linked crate root for {package['name']}")
    names = {p.name for p in folder.iterdir()
             if p.name.upper().startswith(('LICENSE', 'LICENCE', 'COPYING', 'NOTICE'))}
    if package['license_file']:
        names.add(package['license_file'])
    files = {}
    for name in sorted(names):
        path = local_file(folder, name)
        if path:
            data = path.read_bytes()
            # Some registry archives store the literal workspace symlink target.
            if data.strip() and not data.strip().startswith(b'../'):
                files[path.relative_to(folder).as_posix()] = data
    if supplement:
        metadata = local_file(folder, '.cargo_vcs_info.json')
        if not metadata:
            raise ValueError(f"Missing or unsafe revision metadata for {package['name']}")
        info = json.loads(metadata.read_text(encoding='utf-8'))
        # A later license correction can have a different commit than the crate.
        revision = supplement.get('revision') or supplement['source'].rstrip('/').split('/')[-1]
        if revision != info['git']['sha1']:
            raise ValueError(f"License revision mismatch for {package['name']}")
        if 'declaration' in supplement and package['license'] != supplement['declaration']:
            raise ValueError(f"License declaration mismatch for {package['name']}")
        for remote, local in supplement['files'].items():
            path = HERE / 'licenses' / local
            data = path.read_bytes()
            if hashlib.sha256(data).hexdigest() != hashes[local]:
                raise ValueError(f'License checksum mismatch for {local}')
            name = Path(remote).name
            if remote.startswith('reference/'):
                name = 'reference/' + name
            if name in files and files[name] != data:
                raise ValueError(f"Conflicting license files for {package['name']}")
            files[name] = data
    return files


def text_candidate(name, data):
    # Keep notices and URL pointers in the archive, but flag them for review.
    if Path(name).name.upper().startswith('NOTICE'):
        return False
    lines = data.removeprefix(b'\xef\xbb\xbf').splitlines()
    return any(s.strip() and not re.fullmatch(rb'(?:see:?\s+)?<?https?://\S+', s.strip(), re.I)
               for s in lines)


def rust_notices(root):
    host = output('rustc', '-vV').split('host: ')[1].splitlines()[0]
    graph = json.loads(output('cargo', 'metadata', '--locked', '--format-version', '1',
                              '--filter-platform', host))
    packages = {p['id']: p for p in graph['packages']}
    edges = {n['id']: n['deps'] for n in graph['resolve']['nodes']}
    work = [graph['resolve']['root']]
    used = set()
    while work:
        for dep in edges[work.pop()]:
            if dep['pkg'] not in used and any(k['kind'] is None for k in dep['dep_kinds']):
                used.add(dep['pkg'])
                work.append(dep['pkg'])
    index = json.loads((HERE / 'licenses' / 'index.json').read_text(encoding='utf-8'))
    sources = {crate: row for row in index['sources'] for crate in row['crates']}
    lines = []
    with zipfile.ZipFile(root / 'crate-licenses.zip', 'w', zipfile.ZIP_DEFLATED) as z:
        for key in sorted(used):
            package = packages[key]
            name = package['name'] + '-' + package['version']
            supplement = sources.get(name)
            files = crate_files(package, supplement, index['sha256'])
            detail = ''
            if not files:
                detail = '   [license text unavailable]'
            elif supplement and supplement.get('notice_only'):
                detail = '   [upstream notice only at release, release-specific license text unavailable]'
                if 'reference_source' in supplement:
                    detail += ('   Later terms in reference/ (attribution review pending)   '
                               + supplement['reference_source'])
            elif not any(text_candidate(path, data) for path, data in files.items()):
                detail = '   [reference or notice only, license text unavailable]'
            elif supplement and supplement.get('review'):
                detail = f"   [{supplement['review']}]   {supplement['source']}"
            folder = Path(package['manifest_path']).parent
            declared = local_file(folder, package['license_file'])
            label = package['license'] or (declared.relative_to(folder).as_posix()
                                           if declared else 'unspecified')
            lines.append(f"{name}   {label}   "
                         f"https://crates.io/crates/{package['name']}/{package['version']}{detail}")
            for filename, data in files.items():
                entry = zipfile.ZipInfo(name + '/' + filename)
                z.writestr(entry, data, compress_type=zipfile.ZIP_DEFLATED)
    return sorted(lines)


def dependencies(path):
    if sys.platform == 'darwin':
        libraries = [line.strip().split(' (compatibility')[0]
                     for line in output('otool', '-L', path).splitlines()[1:]]
        for lib in libraries:
            if not lib.startswith(('/System/Library/', '/usr/lib/', '@rpath/libswift')):
                raise ValueError(f'Unbundled dependency of {path.name}: {lib}')
        return libraries
    if WIN:
        libraries = [s.strip() for s in output('dumpbin', '/dependents', path).splitlines()
                     if s.strip().lower().endswith('.dll')]
        for lib in libraries:
            name = lib.lower()
            if name.startswith(('libgcc', 'libstdc', 'libwinpthread', 'msvcp14', 'vcruntime')) or (
                    not name.startswith(('api-ms-', 'ext-ms-'))
                    and not (Path('C:/Windows/System32') / name).is_file()):
                raise ValueError(f'Unbundled Windows dependency {path.name}: {lib}')
        return libraries
    libs = output('ldd', path)
    if 'not found' in libs or '/usr/local/' in libs:
        raise ValueError(libs)
    return [s.strip().split(' (0x')[0] for s in libs.splitlines()]


def ffmpeg_details(banner, expected):
    version, compiler, config = banner.splitlines()[:3]
    if version.split()[:3] != ['ffmpeg', 'version', expected]:
        raise ValueError('Unexpected FFmpeg version')
    # Compiler and linker arguments can contain absolute build directories.
    flags = [arg for arg in config.split() if re.fullmatch(r'--(?:enable|disable)-[\w-]+', arg)]
    if '--enable-gpl' not in flags or '--enable-nonfree' in config:
        raise ValueError('Unexpected helper license')
    if re.search(r'[/\\]', version):
        version = 'ffmpeg version ' + expected
    details = [version]
    if not re.search(r'[/\\]', compiler):
        details.append(compiler)
    return [*details, 'configuration (feature flags): ' + ' '.join(flags)]


MODEL_POLICY = json.loads((HERE.parent / 'ocr-models.json').read_bytes())
MODEL_HASHES = {lang: (pins['archive'], pins['model'])
                for lang, pins in MODEL_POLICY['models'].items()}


def tesseract_notices(upstream, installed):
    lines = ['tesseract.js-core 6.1.2  Apache-2.0  TESSERACT-LICENSE']
    revision = MODEL_POLICY['revision']
    models = [r for r in upstream if r['name'].endswith('.traineddata')]
    matched = []
    for lang, hashes in MODEL_HASHES.items():
        name = lang + '.traineddata'
        rows = [r for r in models if r['name'] == name]
        if len(rows) != 1 or installed.get(name) != hashes[1]:
            continue
        row = rows[0]
        package = f'@tesseract.js-data/{lang}'
        if (row.get('url') != f'https://registry.npmjs.org/{package}/-/{lang}-1.0.0.tgz'
                or row.get('member') != f'package/4.0.0_best_int/{name}.gz'
                or (row.get('digest'), row.get('sha256')) != hashes):
            continue
        matched.append(name)
        lines.append(f'{name}  SHA-256 {hashes[1]}')
        lines.append(f'  npm package metadata for {package} 1.0.0 declares MIT')
    if matched:
        lines.extend([
            'Matching model files in naptha/tessdata, 4.0.0_best_int: ' + ', '.join(matched),
            f'  https://github.com/naptha/tessdata/tree/{revision}/4.0.0_best_int',
            f'  Repository license (Apache-2.0)  https://github.com/naptha/tessdata/blob/{revision}/LICENSE',
        ])
    if (len(matched) != len(models) or len(matched) != len(MODEL_HASHES)
            or set(matched) != set(installed)):
        lines.append('[OCR model inventory changed, provenance review required]')
    return lines


def write(root, exe, helpers, dest, revision, version, build, release):
    package = root / 'video-runtime'
    ocr = root / 'ocr-runtime'
    deps = json.loads((HERE / 'sources.json').read_text())
    source = dest / 'Video-Sources.zip'
    with zipfile.ZipFile(source, 'w', zipfile.ZIP_DEFLATED) as z:
        for dep in deps:
            path = helpers / 'sources' / (dep['name'] + '.tar')
            if digest(path) != dep['sha256']:
                raise ValueError(path.name)
            z.writestr(path.name, path.read_bytes())
        for name in ('sources.json', 'video.sh', 'sources.py'):
            z.writestr(name, (HERE / name).read_bytes())
        z.writestr('BUILD.txt', 'Extract to a space-free directory. Run python3 sources.py work\n'
                   'then bash video.sh work on macOS arm64 or Ubuntu x64/arm64. For Windows run\n'
                   'bash video.sh work windows on Ubuntu with the POSIX MinGW-w64 compiler.\n'
                   'Requires a C/C++ toolchain, pkg-config, make, CMake, tar and NASM on x64.\n'
                   'sources.py applies the CMake compatibility edits to x265.\n')
    binaries = [exe, ocr / ('node' + SUFFIX), package / ('ffmpeg' + SUFFIX), package / ('ffprobe' + SUFFIX)]
    expected = next(d['version'] for d in deps if d['name'] == 'ffmpeg')
    version_info = ffmpeg_details(output(binaries[2], '-version'), expected)
    upstream = json.loads((ocr / 'manifest.json').read_text())
    models = {p.name: digest(p) if local_file(ocr, p.name) else None
              for p in ocr.glob('*.traineddata')}
    if not output(binaries[1], '--version').startswith('v24.24.0'):
        raise ValueError('Unexpected Node version')
    if output(binaries[3], '-version').split()[:3] != ['ffprobe', 'version', expected]:
        raise ValueError('Mismatched ffprobe')
    inventory = {p.name: dependencies(p) for p in binaries}
    shutil.copyfile('LICENSE', root / 'ReadyDrop-LICENSE.txt')
    text = [
        f'ReadyDrop {version} ({build})  {revision}', 'ReadyDrop-LICENSE.txt  MIT', '',
        'Standalone FFmpeg and ffprobe executables (GPL-2.0-or-later).',
        'Corresponding sources and build scripts accompany this installer in Video-Sources.zip.',
        'License texts, notices and patent terms are in video-runtime/licenses/.',
        'https://ffmpeg.org/legal.html', *version_info, '',
        *[f"{p['name']} {p['version']}  {p['license']}  {p['url']}" for p in deps],
        '', 'OCR and PDF components in ocr-runtime/',
        'Node.js 24.24.0  MIT and included third parties  NODE-LICENSE',
        *tesseract_notices(upstream, models),
        '@hyzyla/pdfium 3.0.1  MIT  PDFIUM-LICENSE.md',
        'PDFium WASM and Emscripten glue  PDFIUM-NOTICES.md',
        *sorted({row['url'] for row in upstream}), '',
        'Target Cargo dependency inventory. Available crate license files are in crate-licenses.zip.',
        *rust_notices(root), '', 'Updates via ' + release['backend']]
    if WIN:
        text.append('See WinSparkle-COPYING.txt, WinSparkle-COPYING.expat.txt and WinSparkle-AUTHORS.txt')
    elif sys.platform == 'darwin':
        text.append('See Sparkle-LICENSE.txt')
    (root / 'THIRD_PARTY_NOTICES.txt').write_text('\n'.join(text) + '\n', encoding='utf-8')
    manifest = dict(update=release, version=version, build=build, revision=revision, os=sys.platform,
                    arch=platform.machine(), dependencies=inventory, ffmpeg=version_info,
                    sources=deps, source_sha256=digest(source), ocr=upstream,
                    files={p.relative_to(root).as_posix(): digest(p) for p in sorted(root.rglob('*'))
                           if p.is_file() and p != exe})
    (root / 'runtime.json').write_text(json.dumps(manifest, indent=2) + '\n', encoding='utf-8')
    for name in ('runtime.json', 'THIRD_PARTY_NOTICES.txt'):
        shutil.copyfile(root / name, dest / name)
