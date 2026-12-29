"""Native packaging steps. Developer credentials are opt-in and never read in PR builds."""
import os
from pathlib import Path
import plistlib
import shutil
import struct
import subprocess
import sys
import xml.etree.ElementTree as ET

from targets import LINUX, native, check_elf
from notices import HERE, WIN, output

MAC = sys.platform == 'darwin'
IDENTITY = 'com.madebydaniz.readydrop'
APPLE = os.getenv('RD_DEVELOPER_ID', '-')
CERT = os.getenv('RD_SIGN_THUMBPRINT')


def run(*args, **kwargs):
    subprocess.run(args, check=True, **kwargs)


def windows_resource(work):
    run('powershell', '-NoProfile', '-File', HERE / 'windows.ps1', work)
    data = (work / 'icon.png').read_bytes()
    (work / 'icon.ico').write_bytes(struct.pack('<HHHBBBBHHII', 0, 1, 1, 0, 0, 0, 0,
                                               1, 32, len(data), 22) + data)
    (work / 'icon.rc').write_text('1 ICON "icon.ico"\n')
    run('rc', '/nologo', 'icon.rc', cwd=work)
    return work / 'icon.res'


def sign(path, node=False):
    if MAC:
        args = ['codesign', '--force', '--sign', APPLE]
        if APPLE != '-':
            args += ['--options', 'runtime', '--timestamp']
            if node:
                opts = path.parents[5] / 'node-entitlements.plist'
                opts.write_bytes(plistlib.dumps({'com.apple.security.cs.allow-jit': True}))
                args += ['--entitlements', opts]
        run(*args, path)
        run('codesign', '--verify', '--strict', path)
    elif WIN and CERT:
        run('signtool', 'sign', '/sha1', CERT, '/fd', 'SHA256', '/tr',
            os.environ['RD_TIMESTAMP_URL'], '/td', 'SHA256', path)
        run('signtool', 'verify', '/pa', path)


def mac(work, app, dest, name, version, build, revision, release):
    contents = app / 'Contents'
    icons = work / 'ReadyDrop.iconset'
    icons.mkdir()
    for side in (16, 32, 128, 256, 512):
        for factor, suffix in [(1, ''), (2, '@2x')]:
            run('sips', '-Z', str(side * factor), 'assets/readydrop.png', '--out',
                icons / f'icon_{side}x{side}{suffix}.png', stdout=subprocess.DEVNULL)
    run('iconutil', '-c', 'icns', icons, '-o', contents / 'Resources/ReadyDrop.icns')
    info = dict(CFBundleIdentifier=IDENTITY, CFBundleExecutable='readydrop', CFBundleName='ReadyDrop',
                CFBundleDisplayName='ReadyDrop', CFBundlePackageType='APPL', CFBundleIconFile='ReadyDrop.icns',
                CFBundleShortVersionString=version, CFBundleVersion=str(build), ReadyDropCommit=revision,
                LSUIElement=True, NSHighResolutionCapable=True, LSMinimumSystemVersion=release['minimum'],
                ReadyDropChannel=release['channel'], ReadyDropTarget=release['target'],
                SUFeedURL=release['feed'], SUPublicEDKey=release['key'],
                SUEnableAutomaticChecks=False, SUAutomaticallyUpdate=False, SUAllowsAutomaticUpdates=False,
                SUVerifyUpdateBeforeExtraction=True)
    if release['lab']:
        info['CFBundleIdentifier'] += '.lab'
        info['NSAppTransportSecurity'] = {'NSAllowsLocalNetworking': True}
    (contents / 'Info.plist').write_bytes(plistlib.dumps(info))
    sign(app)
    run('codesign', '--verify', '--deep', '--strict', app)
    (app.parent / 'Applications').symlink_to('/Applications')
    dmg = dest / (name + '.dmg')
    import finder
    finder.create(work, app.parent, dmg)
    if APPLE != '-':
        sign(dmg)
        if profile := os.getenv('RD_NOTARY_PROFILE'):
            run('xcrun', 'notarytool', 'submit', dmg, '--keychain-profile', profile, '--wait')
            run('xcrun', 'stapler', 'staple', dmg)
            run('xcrun', 'stapler', 'validate', dmg)
    run('hdiutil', 'verify', dmg)
    return dmg


def windows(work, root, dest, name, version, build, release):
    identity = ET.parse('Package.appxmanifest').find('{*}Identity').attrib['Name']
    if release['lab']:
        identity += '.lab'
    compiler = shutil.which('iscc') or str(Path(os.environ['ProgramFiles(x86)']) / 'Inno Setup 6/ISCC.exe')
    flags = []
    if CERT:
        flags = ['/DSigned=1', f'/Srd=signtool sign /sha1 {CERT} /fd SHA256 /tr '
                 + os.environ['RD_TIMESTAMP_URL'] + ' /td SHA256 $f']
    run(compiler, '/Qp', '/DIdentity=' + identity, '/DVersion=' + version, f'/DBuild={build}',
        '/DName=' + name, '/DChannel=' + release['channel'], '/DMinimum=' + release['minimum'], f'/DDest={dest}', f'/DLayout={root}', f'/DIcon={work}/icon.ico',
        *flags, HERE / 'installer.iss')
    exe = dest / (name + '.exe')
    if CERT:
        run('signtool', 'verify', '/pa', exe)
    return exe


def linux(layout, dest, name, version, build, release):
    target = native()
    if release['target'] != target:
        raise ValueError('Package layout does not match the host')
    arch = LINUX[target][0]
    if output('dpkg', '--print-architecture') != arch:
        raise ValueError('dpkg architecture mismatch')
    share = layout / 'usr/share'
    desktop = share / 'applications' / (IDENTITY + '.desktop')
    icon = share / 'icons/hicolor/512x512/apps/readydrop.png'
    icon.parent.mkdir(parents=True)
    run('gdk-pixbuf-thumbnailer', '-s', '512', Path('assets/readydrop.png').resolve(), icon)
    if struct.unpack('>II', icon.read_bytes()[16:24]) != (512, 512):
        raise ValueError('Unexpected launcher icon dimensions')
    status = share / 'icons/hicolor/scalable/status/readydrop-symbolic.svg'
    status.parent.mkdir(parents=True)
    shutil.copyfile('assets/readydrop-symbolic.svg', status)
    desktop.parent.mkdir(parents=True)
    desktop.write_text('[Desktop Entry]\nType=Application\nName=ReadyDrop\nIcon=readydrop\n'
                       'Exec=/opt/readydrop/readydrop\nTerminal=false\nCategories=Utility;\n')
    check_elf(layout, target, {'opt/readydrop/readydrop', 'opt/readydrop/ocr-runtime/node'})
    size = sum((p.stat().st_size + 1023) // 1024 if p.is_file() else 1 for p in layout.rglob('*'))
    control = layout / 'DEBIAN/control'
    control.parent.mkdir()
    control.write_text(f"""Package: readydrop
Version: {version}-{build}
Architecture: {arch}
Installed-Size: {size}
Section: utils
Priority: optional
X-ReadyDrop-Channel: {release["channel"]}
X-ReadyDrop-Target: {release["target"]}
X-ReadyDrop-Minimum: {release["minimum"]}
Maintainer: madebydaniz <noreply@github.com>
Depends: libc6 (>= 2.39), libstdc++6, libgcc-s1, libgtk-3-0t64, libdbus-1-3, libfontconfig1, libfreetype6, libxcb1, libxcb-render0, libxcb-shape0, libxcb-xfixes0, libxcb-xkb1, libxkbcommon-x11-0, libwayland-client0, libwayland-cursor0, libvulkan1, libsecret-1-0, ca-certificates, xdg-utils
Recommends: mesa-vulkan-drivers, fonts-dejavu-core, xdg-desktop-portal, xdg-desktop-portal-gtk, packagekit-tools
Description: ReadyDrop desktop shelf and offline processing tools
 Collect and transform images, documents, archives and video locally.
""")
    deb = dest / (name + '.deb')
    run('dpkg-deb', '--root-owner-group', '-Zxz', '-z4', '--build', layout, deb)
    return deb
