"""Offline tests for the Cargo notice collector, without building a package."""
import json
from pathlib import Path
import tempfile
import unittest

from notices import HERE, crate_files, digest


class CrateNotices(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.folder = Path(work.name)
        self.package = dict(name='fixture', manifest_path=str(self.folder / 'Cargo.toml'),
                            license_file=None)
        index = json.loads((HERE / 'licenses' / 'index.json').read_text(encoding='utf-8'))
        self.sources = index['sources']
        self.hashes = index['sha256']

    def test_registry_spelling_and_pointer(self):
        (self.folder / 'LICENCE').write_bytes(b'local terms')
        (self.folder / 'LICENSE').write_bytes(b'../LICENSE')
        (self.folder / 'COPYING').write_bytes(b'')
        self.assertEqual(crate_files(self.package, None, {}), {'LICENCE': b'local terms'})

    def test_exact_revision_and_integrity(self):
        row = next(r for r in self.sources if 'plotters-0.3.7' in r['crates'])
        vcs = self.folder / '.cargo_vcs_info.json'
        vcs.write_text(json.dumps(dict(git=dict(sha1='wrong'))), encoding='utf-8')
        with self.assertRaisesRegex(ValueError, 'revision mismatch'):
            crate_files(self.package, row, self.hashes)
        revision = row['source'].rstrip('/').split('/')[-1]
        vcs.write_text(json.dumps(dict(git=dict(sha1=revision))), encoding='utf-8')
        (self.folder / 'LICENSE').write_bytes(b'../LICENSE')
        with self.assertRaisesRegex(ValueError, 'checksum mismatch'):
            crate_files(self.package, row, {row['files']['LICENSE']: 'wrong'})
        text = crate_files(self.package, row, self.hashes)['LICENSE']
        self.assertIn(b'Permission is hereby granted', text)

    def test_pins_are_unique_and_all_assets_verified(self):
        crates = [c for row in self.sources for c in row['crates']]
        self.assertEqual(len(crates), len(set(crates)))
        self.assertEqual(set(self.hashes),
                         {f for row in self.sources for f in row['files'].values()})
        for name, sha256 in self.hashes.items():
            self.assertEqual(digest(HERE / 'licenses' / name), sha256)


if __name__ == '__main__':
    unittest.main()
