"""Stage an appcast and its asset locally. Never upload anything."""
import argparse
import html
import json
from pathlib import Path
import shutil
import xml.etree.ElementTree as ET

from layout import MAC, WIN, run
from notices import digest, output

SPARKLE = 'http://www.andymatuschak.org/xml-namespaces/sparkle'
ET.register_namespace('sparkle', SPARKLE)


def appcast(r, asset, signature, notes, pages):
    sub = ET.SubElement
    ns = '{' + SPARKLE + '}'
    rss = ET.Element('rss', version='2.0')
    channel = sub(rss, 'channel')
    sub(channel, 'title').text = f"ReadyDrop · {r['channel']} · {r['target']}"
    item = sub(channel, 'item')
    sub(item, 'title').text = f"ReadyDrop {r['version']} ({r['build']})"
    for name in ('version', 'shortVersionString', 'minimumSystemVersion'):
        field = dict(version='build', shortVersionString='version', minimumSystemVersion='minimum')[name]
        sub(item, ns + name).text = str(r[field])
    sub(item, 'description').text = '<p>' + html.escape(notes).replace('\n', '<br>') + '</p>'
    tag = f"{r['channel']}-{r['version']}-{r['build']}"
    url = f"{r['downloads']}/{tag}/{asset.name}"
    enclosure = sub(item, 'enclosure', url=url, type='application/octet-stream',
                    length=str(asset.stat().st_size))
    enclosure.set(ns + 'edSignature', signature)
    if r['target'] == 'windows-x64':
        enclosure.set(ns + 'os', r['target'])
        if r['lab']:
            enclosure.set(ns + 'installerArguments', '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART')
    path = pages / 'updates' / r['channel'] / r['target']
    path.mkdir(parents=True, exist_ok=True)
    ET.indent(rss)
    ET.ElementTree(rss).write(path / 'appcast.xml', encoding='utf-8', xml_declaration=True)
    summary = dict(r, url=url, sha256=digest(asset), size=asset.stat().st_size)
    (path / 'manifest.json').write_text(json.dumps(summary, indent=2) + '\n', encoding='utf-8')
    return path


def write_notes(pages, channel, notes):
    path = pages / 'notes' / channel
    path.mkdir(parents=True, exist_ok=True)
    (path / 'index.html').write_text('<!doctype html><meta charset="utf-8"><title>ReadyDrop</title>'
            '<h1>ReadyDrop</h1><p>' + html.escape(notes).replace('\n', '<br>') + '</p>', encoding='utf-8')


def stage(folder, dest, notes, account=None, key_file=None):
    delivery = folder / 'delivery'
    data = json.loads((delivery / 'runtime.json').read_bytes())
    r = data['update']
    if (r['target'], r['build'], r['version']) != ('macos-arm64' if MAC else 'windows-x64',
                                                   data['build'], data['version']):
        raise ValueError('Wrong package or platform')
    target = dest / 'releases' / f"{r['channel']}-{r['version']}-{r['build']}"
    target.mkdir(parents=True, exist_ok=True)
    if MAC:
        sdk = folder / 'sdk/bin'
        if not account or output(sdk / 'generate_keys', '--account', account, '-p') != r['key']:
            raise ValueError('Expected existing matching Sparkle keychain account')
        dmg, = delivery.glob('*.dmg')
        app = folder / 'layout/ReadyDrop.app'
        run('codesign', '--verify', '--deep', '--strict', app)
        if (app / 'Contents/Resources/runtime.json').read_bytes() != (delivery / 'runtime.json').read_bytes():
            raise ValueError('Unexpected bundle')
        asset = target / (dmg.stem + '.zip')
        run('ditto', '-c', '-k', '--sequesterRsrc', '--keepParent', app, asset)
        tool = sdk / 'sign_update'
        signature = output(tool, '--account', account, '-p', asset)
        run(tool, '--account', account, '--verify', asset, signature)
    elif WIN:
        tool = folder / 'sdk/WinSparkle-0.9.4/bin/winsparkle-tool.exe'
        installer, = delivery.glob('*.exe')
        if not key_file or not key_file.is_file():
            raise ValueError('External WinSparkle key required')
        asset = target / installer.name
        shutil.copyfile(installer, asset)
        signature = output(tool, 'sign', '-f', key_file, asset)
        run(tool, 'verify', '-p', r['key'], '-s', signature, asset)
    else:
        raise ValueError('Use the signed APT repository for Linux')
    pages = dest / 'pages'
    write_notes(pages, r['channel'], notes)
    path = appcast(r, asset, signature, notes, pages)
    if MAC:
        run(tool, '--account', account, '--disable-signing-warning', path / 'appcast.xml')
    print('Verified', asset.name, digest(asset))
    return asset


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('folder', type=Path)
    parser.add_argument('dest', type=Path)
    parser.add_argument('notes', type=Path)
    parser.add_argument('--account')
    parser.add_argument('--key-file', type=Path)
    args = parser.parse_args()
    stage(args.folder.resolve(), args.dest.resolve(), args.notes.read_text(encoding='utf-8'),
          args.account, args.key_file)
