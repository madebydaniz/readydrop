"""Pin native update clients. No publisher credentials enter the build."""
import base64
import json
import os
from pathlib import Path
import shutil
import tempfile
from urllib.parse import urlsplit
import zipfile

from layout import MAC, WIN, APPLE, run
from notices import HERE, digest

SPARKLE = ('https://github.com/sparkle-project/Sparkle/releases/download/2.11.1/Sparkle-2.11.1.tar.xz',
           'd1ab0b72bb04127d1bc3c530a65521a69399149c772d18937e4b5a18a73ade98')
WINSPARKLE = ('https://github.com/vslavik/winsparkle/releases/download/v0.9.4/WinSparkle-0.9.4.zip',
              '6037df37fc263bd1650a1c4949681a9d40ffe991d01f35892a406cb5d103c976')


def options(parser):
    parser.add_argument('--channel', choices=['internal', 'stable'], default='internal')
    parser.add_argument('--site')
    parser.add_argument('--downloads')
    parser.add_argument('--public-key', type=Path)
    parser.add_argument('--test-profile', type=Path, help='isolated local updater lab only')
    parser.add_argument('--test-build', type=int)
    parser.add_argument('--qa-baseline', action='store_true',
                        help='reconstruct an internal predecessor without changing the release ledger')
    parser.add_argument('--sdk', type=Path, help='offline copy of pinned upstream archive')


def configure(args, version, target):
    config = json.loads((HERE / 'release.json').read_text())
    lab = args.test_profile is not None
    os.environ.pop('RD_UPDATER_TEST_PROFILE', None)
    if lab:
        profile = args.test_profile.resolve()
        if (args.channel != 'internal' or not profile.is_relative_to(Path(tempfile.gettempdir()).resolve())
                or profile.name != 'ReadyDropLab' or not args.site):
            raise SystemExit('Use a dedicated temporary ReadyDropLab profile and internal feed')
        os.environ['RD_UPDATER_TEST_PROFILE'] = str(profile)
    if args.test_build is not None and not lab:
        raise SystemExit('Build overrides require an isolated lab')
    build = config['build'] if args.test_build is None else args.test_build
    if args.qa_baseline:
        if args.channel != 'internal' or lab or args.test_build is not None or args.site != 'https://qa.invalid':
            raise SystemExit('Reconstruction requires an isolated QA endpoint')
        build -= 1
    if not config['previous_build'] < build <= config['build'] <= 65535:
        raise SystemExit('Advance the release ledger before packaging')
    channel = args.channel
    site = (args.site or config['site']).rstrip('/')
    downloads = (args.downloads or (site if lab or site == 'https://qa.invalid' else config['downloads'])).rstrip('/')
    for base in (site, downloads):
        url = urlsplit(base)
        local = lab and url.scheme == 'http' and url.hostname == '127.0.0.1'
        if (not url.hostname or url.username or url.password or url.query or url.fragment
                or (not local and url.scheme != 'https')):
            raise SystemExit('Expected HTTPS base URL without credentials')
    internal = (HERE / 'internal.pub').read_text().strip()
    key = ''
    if MAC or WIN:
        key = args.public_key.read_text().strip() if args.public_key else internal
        if len(base64.b64decode(key, validate=True)) != 32:
            raise SystemExit('Expected Ed25519 public key')
        if channel == 'stable' and key == internal:
            raise SystemExit('Dedicated stable update key required')
        if channel == 'internal' and not lab and key != internal:
            raise SystemExit('Internal packages use the pinned project key')
    feed = f'{site}/updates/{channel}/{target}'
    feed += '/apt/' if target.startswith('linux') else '/appcast.xml'
    release = dict(version=version, build=build, target=target, channel=channel,
                   minimum=config['minimum'][target], feed=feed, key=key,
                   downloads=downloads, notes=f'{site}/notes/{channel}/index.html',
                   backend='Sparkle 2.11.1' if MAC else 'WinSparkle 0.9.4' if WIN else 'APT',
                   lab=lab)
    os.environ['RD_RELEASE_JSON'] = json.dumps(release, sort_keys=True)
    return release


def sdk(work, archive=None):
    url, expected = SPARKLE if MAC else WINSPARKLE
    if archive is None:
        archive = work / 'sdk.bin'
        run('curl', '-fsSL', '--retry', '3', '--proto', '=https', url, '-o', archive)
    if digest(archive) != expected:
        raise SystemExit('Unexpected updater SDK digest')
    path = work / 'sdk'
    path.mkdir()
    if MAC:
        run('tar', '-xf', archive, '-C', path)
        return path
    with zipfile.ZipFile(archive) as source:
        source.extractall(path)
    return path / 'WinSparkle-0.9.4'


def embed(work, root, release, archive):
    if not (WIN or MAC):
        return
    src = sdk(work, archive)
    if WIN:
        shutil.copy(src / 'x64/Release/WinSparkle.dll', root)
        for file in ('COPYING', 'COPYING.expat', 'AUTHORS'):
            shutil.copy(src / file, root / ('WinSparkle-' + file + '.txt'))
        return
    shutil.copy(src / 'LICENSE', root / 'Sparkle-LICENSE.txt')
    frameworks = root.parent / 'Frameworks'
    frameworks.mkdir()
    framework = frameworks / 'Sparkle.framework'
    run('ditto', src / framework.name, framework)
    if APPLE != '-':
        for item in ('XPCServices/Downloader.xpc', 'XPCServices/Installer.xpc',
                     'Updater.app', 'Autoupdate', '.'):
            run('codesign', '--force', '--sign', APPLE, '--timestamp', '--options', 'runtime',
                '--preserve-metadata=entitlements', framework / 'Versions/B' / item)
    bridge = frameworks / 'ReadyDropUpdates.dylib'
    run('xcrun', 'clang', '-dynamiclib', '-fobjc-arc', '-mmacosx-version-min=' + release['minimum'],
        '-DRD_QA=' + str(int(release['lab'])), '-F', frameworks, '-framework', 'Sparkle',
        '-framework', 'Cocoa', '-Wl,-rpath,@loader_path', '-o', bridge, HERE / 'sparkle.m')
    from layout import sign
    sign(bridge)
