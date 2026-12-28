"""Set Finder metadata on a private writable volume before compression and signing."""
from contextlib import contextmanager
from pathlib import Path
import plistlib
import shutil
import subprocess as sp

from ds_store import DSStore
from mac_alias import Alias

POSITIONS = {'ReadyDrop.app': (180, 200), 'Applications': (480, 200)}
BOUNDS = '{{160, 120}, {660, 400}}'


@contextmanager
def volume(image, root, mode):
    info = sp.check_output(['hdiutil', 'attach', image, mode, '-nobrowse', '-noautoopen',
                            '-mountpoint', root, '-plist'])
    devices = plistlib.loads(info)['system-entities']
    device, = [e['dev-entry'] for e in devices if 'mount-point' in e]
    try:
        yield
    finally:
        sp.run(['hdiutil', 'detach', device], check=True)


def verify(root):
    visible = {p.name for p in root.iterdir() if not p.name.startswith('.')}
    if visible != POSITIONS.keys() or (root / 'Applications').readlink() != Path('/Applications'):
        raise ValueError('Unexpected Finder contents')
    with DSStore.open(str(root / '.DS_Store'), 'r') as store:
        view = store['.']['icvp']
        if (view['iconSize'] != 112 or not view['backgroundImageAlias']
                or store['.']['bwsp']['WindowBounds'] != BOUNDS
                or any(tuple(store[k]['Iloc']) != v for k, v in POSITIONS.items())):
            raise ValueError('Finder layout lost after conversion')
    sp.run(['codesign', '--verify', '--deep', '--strict', root / 'ReadyDrop.app'], check=True)


def create(work, layout, dmg, theme='Light'):
    if theme not in ('Light', 'Dark'):
        raise ValueError('Expected Light or Dark')
    background = layout / '.background'
    background.mkdir()
    shutil.copyfile(Path(__file__).parent / 'dmg' / (theme + '.tiff'), background / 'wall.tiff')
    image = work / 'editable.dmg'
    root = work / 'volume'
    sp.run(['hdiutil', 'create', '-volname', 'ReadyDrop', '-format', 'UDRW',
            '-fs', 'HFS+', '-srcfolder', layout, image], check=True)
    with volume(image, root, '-readwrite'):
        alias = Alias.for_file(str(root / '.background/wall.tiff')).to_bytes()
        with DSStore.open(str(root / '.DS_Store'), 'w+') as store:
            store['.']['vSrn'] = ('long', 1)
            store['.']['icvl'] = (b'type', 'icnv')
            store['.']['bwsp'] = dict(WindowBounds=BOUNDS, ShowToolbar=False,
                                      ShowStatusBar=False, ShowSidebar=False, ShowPathbar=False,
                                      ShowTabView=False, ContainerShowSidebar=False)
            store['.']['icvp'] = dict(viewOptionsVersion=1, backgroundType=2,
                                      backgroundImageAlias=alias, iconSize=112., textSize=13.,
                                      labelOnBottom=True, arrangeBy='none', showItemInfo=False,
                                      showIconPreview=True, gridSpacing=100., gridOffsetX=0.,
                                      gridOffsetY=0., scrollPositionX=0., scrollPositionY=0.)
            for item, center in POSITIONS.items():
                store[item]['Iloc'] = center
    sp.run(['hdiutil', 'convert', image, '-format', 'UDZO', '-o', dmg], check=True)
    with volume(dmg, root, '-readonly'):
        verify(root)
