import json
from pathlib import Path
import tempfile
import unittest
import tarfile
import sys

from delivery import check, helpers, native
from notices import digest


class PackageBytes(unittest.TestCase):
    def test_cache(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            path = root / 'helpers.tar'
            for target in [native(), 'other']:
                (root / 'target.txt').write_text(target)
                with tarfile.open(path, 'w') as archive:
                    archive.add(root / 'target.txt', arcname='target.txt')
                if target == native():
                    helpers(path, digest(path), native())
                else:
                    with self.assertRaises(ValueError):
                        helpers(path, digest(path), native())
                with self.assertRaises(ValueError):
                    helpers(path, '0' * 64, native())

    def test_digest_and_binding(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            runtime = dict(revision='123', update=dict(target='target', channel='internal', lab=False), build=5)
            (root/'runtime.json').write_text(json.dumps(runtime))
            binary = root / ('file'+{'darwin': '.dmg', 'win32': '.exe', 'linux': '.deb'}[sys.platform])
            binary.write_bytes(b'validated')
            for item in ('Video-Sources.zip', 'THIRD_PARTY_NOTICES.txt'):
                (root / item).write_text('fixture')
            sums = ''.join(f'{digest(f)}  {f.name}\n' for f in root.iterdir())
            (root/'SHA256SUMS').write_text(sums)
            self.assertEqual(check(root,'target','123')['build'], 5)
            for args in [('target','321'),('other','123')]:
                with self.assertRaises(ValueError):
                    check(root,*args)
            binary.write_bytes(b'replaced')
            with self.assertRaises(ValueError):
                check(root,'target','123')
