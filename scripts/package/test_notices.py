"""Offline tests for the notice collector, without building a package."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile

from notices import (HERE, MODEL_HASHES, crate_files, digest, ffmpeg_details,
                     rust_notices, tesseract_notices)


class ModelNotices(unittest.TestCase):
    def setUp(self):
        self.rows = [
            dict(name=lang + '.traineddata', digest=archive, sha256=model,
                 member=f'package/4.0.0_best_int/{lang}.traineddata.gz',
                 url=f'https://registry.npmjs.org/@tesseract.js-data/{lang}/-/{lang}-1.0.0.tgz')
            for lang, (archive, model) in MODEL_HASHES.items()
        ]
        self.installed = {row['name']: row['sha256'] for row in self.rows}

    def test_core_package_and_model_repository_are_distinct(self):
        lines = tesseract_notices(self.rows, self.installed)
        self.assertEqual(lines, tesseract_notices(list(reversed(self.rows)), self.installed))
        self.assertEqual([s for s in lines if 'TESSERACT-LICENSE' in s],
                         ['tesseract.js-core 6.1.2  Apache-2.0  TESSERACT-LICENSE'])
        self.assertEqual(sum('declares MIT' in s for s in lines), 3)
        self.assertTrue(any('Repository license (Apache-2.0)' in s for s in lines))
        self.assertFalse(any('review required' in s for s in lines))

    def test_changed_evidence_does_not_inherit_the_previous_claim(self):
        for field in ('digest', 'sha256', 'url', 'member'):
            with self.subTest(field=field):
                rows = [dict(r, **{field: 'changed'}) if r['name'] == 'fas.traineddata'
                        else r for r in self.rows]
                text = '\n'.join(tesseract_notices(rows, self.installed))
                self.assertIn('review required', text)
                self.assertNotIn('fas.traineddata', text)
                self.assertNotIn('@tesseract.js-data/fas', text)
                self.assertIn('eng.traineddata', text)

    def test_missing_duplicate_and_additional_model_are_flagged(self):
        for rows in ([], self.rows[:-1], self.rows + self.rows,
                     self.rows + [dict(name='extra.traineddata')]):
            with self.subTest(count=len(rows)):
                text = '\n'.join(tesseract_notices(rows, self.installed))
                self.assertIn('review required', text)
                if not rows or len(rows) == 6:
                    self.assertNotIn('naptha/tessdata', text)

    def test_installed_bytes_must_match_the_manifest(self):
        changed = dict(self.installed)
        changed['eng.traineddata'] = '0' * 64
        text = '\n'.join(tesseract_notices(self.rows, changed))
        self.assertIn('review required', text)
        self.assertNotIn('eng.traineddata', text)
        self.assertNotIn('@tesseract.js-data/eng', text)
        self.assertIn('fas.traineddata', text)


class HelperNotices(unittest.TestCase):
    def test_feature_flags_exclude_build_paths_and_preserve_license_checks(self):
        banner = ('ffmpeg version 8.1.4\nbuilt with clang\n'
                  'configuration: --enable-gpl --enable-libx264 --disable-network '
                  '--extra-cflags=-I/private/tmp/work/prefix/include '
                  r'--extra-ldflags=-LC:\Users\builder\prefix\lib')
        self.assertEqual(ffmpeg_details(banner, '8.1.4'), [
            'ffmpeg version 8.1.4', 'built with clang',
            'configuration (feature flags): --enable-gpl --enable-libx264 --disable-network'])
        for invalid in (banner + ' --enable-nonfree', banner.replace('--enable-gpl', '--disable-gpl')):
            with self.assertRaisesRegex(ValueError, 'license'):
                ffmpeg_details(invalid, '8.1.4')
        with self.assertRaisesRegex(ValueError, 'version'):
            ffmpeg_details(banner, '8.1')
        private = banner.replace('clang', '/tmp/toolchain/clang')
        self.assertNotIn('/tmp', '\n'.join(ffmpeg_details(private, '8.1.4')))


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

    def test_related_terms_keep_the_release_policy_and_declaration(self):
        counts = {'MIT': 0, 'Zlib OR Apache-2.0 OR MIT': 0}
        for row in self.sources:
            if not row.get('notice_only'):
                continue
            declaration = row['declaration']
            counts[declaration] += len(row['crates'])
            revision = row['source'].rstrip('/').split('/')[-1]
            (self.folder / '.cargo_vcs_info.json').write_text(
                json.dumps(dict(git=dict(sha1=revision))), encoding='utf-8')
            self.package['license'] = declaration
            files = crate_files(self.package, row, self.hashes)
            self.assertIn(b'Apple SDKs', files['LICENSE.md'])
            terms = {'reference/LICENSE-MIT.txt'}
            if declaration != 'MIT':
                terms.update(('reference/LICENSE-APACHE.txt', 'reference/LICENSE-ZLIB.txt'))
            self.assertEqual(set(files), terms | {'LICENSE.md'})
            self.package['license'] = 'mismatched'
            with self.assertRaisesRegex(ValueError, 'declaration mismatch'):
                crate_files(self.package, row, self.hashes)
        self.assertEqual(counts, {'MIT': 4, 'Zlib OR Apache-2.0 OR MIT': 15})

    def test_later_source_never_replaces_the_recorded_crate_revision(self):
        for row in self.sources:
            if 'revision' not in row:
                continue
            self.package['license'] = row['declaration']
            vcs = self.folder / '.cargo_vcs_info.json'
            later = row['source'].rstrip('/').split('/')[-1]
            vcs.write_text(json.dumps(dict(git=dict(sha1=later))), encoding='utf-8')
            with self.assertRaisesRegex(ValueError, 'revision mismatch'):
                crate_files(self.package, row, self.hashes)
            vcs.write_text(json.dumps(dict(git=dict(sha1=row['revision']))), encoding='utf-8')
            files = crate_files(self.package, row, self.hashes)
            self.assertTrue(any(b'Permission is hereby granted' in data for data in files.values()))

    def collect(self, license_file=None):
        crate = dict(self.package, id='dep', version='1.0.0', license_file=license_file,
                     license=None if license_file else 'MIT')
        edge = dict(pkg='dep', dep_kinds=[dict(kind=None)])
        nodes = [dict(id='app', deps=[edge]), dict(id='dep', deps=[])]
        metadata = dict(packages=[crate], resolve=dict(root='app', nodes=nodes))
        with patch('notices.output', side_effect=['host: mock-target', json.dumps(metadata)]):
            line, = rust_notices(self.folder)
        with zipfile.ZipFile(self.folder / 'crate-licenses.zip') as archive:
            files = {path: archive.read(path) for path in archive.namelist()}
        return line, files

    def test_notice_only_stays_in_archive_and_is_flagged(self):
        (self.folder / 'NOTICE.txt').write_bytes(b'Authors and acknowledgements')
        line, files = self.collect()
        self.assertEqual(files, {'fixture-1.0.0/NOTICE.txt': b'Authors and acknowledgements'})
        self.assertIn('license text unavailable', line)

    def test_url_only_stays_in_archive_and_is_flagged(self):
        for link in (b'https://example.invalid/terms\n', b'See https://example.invalid/terms'):
            with self.subTest(link=link):
                (self.folder / 'LICENSE').write_bytes(link)
                line, files = self.collect()
                self.assertEqual(files, {'fixture-1.0.0/LICENSE': link})
                self.assertIn('license text unavailable', line)

    def test_declared_nested_file_keeps_its_relative_path(self):
        path = self.folder / 'docs' / 'terms.txt'
        path.parent.mkdir()
        path.write_bytes(b'Fixture terms')
        for declared in ('docs/terms.txt', str(path)):
            with self.subTest(declared=declared):
                line, files = self.collect(declared)
                self.assertEqual(files, {'fixture-1.0.0/docs/terms.txt': b'Fixture terms'})
                self.assertNotIn('unavailable', line)
                self.assertNotIn(str(self.folder), line)

    def test_notice_alongside_license_does_not_hide_primary_text(self):
        (self.folder / 'NOTICE').write_bytes(b'Credits')
        (self.folder / 'LICENSE').write_bytes(b'Terms follow.\nhttps://example.invalid/terms\n')
        line, files = self.collect()
        self.assertEqual(len(files), 2)
        self.assertNotIn('unavailable', line)

    def test_declared_file_outside_crate_is_not_copied(self):
        with tempfile.TemporaryDirectory(dir=self.folder.parent) as tmp:
            outside = Path(tmp) / 'terms.txt'
            outside.write_bytes(b'Outside the crate')
            for value in (str(outside), '../' + outside.parent.name + '/terms.txt'):
                line, files = self.collect(value)
                self.assertFalse(files)
                self.assertIn('license text unavailable', line)

    def test_linked_directory_is_not_followed(self):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp) / 'terms.txt').write_bytes(b'Outside the crate')
            try:
                (self.folder / 'docs').symlink_to(tmp, target_is_directory=True)
            except (OSError, NotImplementedError) as error:
                self.skipTest(str(error))
            line, files = self.collect('docs/terms.txt')
            self.assertFalse(files)
            self.assertIn('license text unavailable', line)

    def test_notice_and_link_are_both_preserved(self):
        (self.folder / 'NOTICE').write_bytes(b'Credits')
        link = b'\xef\xbb\xbf  SEE: <https://example.invalid/terms> \r\n'
        (self.folder / 'COPYING').write_bytes(link)
        line, files = self.collect()
        self.assertIn('license text unavailable', line)
        self.assertEqual(files['fixture-1.0.0/COPYING'], link)
        self.assertEqual(files['fixture-1.0.0/NOTICE'], b'Credits')

    def test_reparse_point_and_unsafe_names(self):
        from types import SimpleNamespace
        import stat

        docs = self.folder / 'docs'
        docs.mkdir()
        (docs / 'terms.txt').write_bytes(b'External')
        original = Path.lstat

        def metadata(path):
            if path == docs:
                return SimpleNamespace(st_mode=stat.S_IFDIR,
                                       st_file_attributes=stat.FILE_ATTRIBUTE_REPARSE_POINT)
            return original(path)

        with patch.object(Path, 'lstat', metadata):
            line, files = self.collect('docs/terms.txt')
        self.assertFalse(files)
        self.assertIn('license text unavailable', line)
        for name in ('../outside', r'..\outside', 'C:outside', 'docs/../docs/terms.txt'):
            line, files = self.collect(name)
            self.assertFalse(files)
            self.assertNotIn(name, line)
            self.assertIn('unavailable', line)

    def test_no_follow_for_registry_file_or_revision(self):
        with tempfile.TemporaryDirectory() as tmp:
            external = Path(tmp) / 'info'
            external.write_bytes(b'{"git":{"sha1":"wrong"}}')
            try:
                (self.folder / 'LICENSE').symlink_to(external)
                (self.folder / '.cargo_vcs_info.json').symlink_to(external)
            except (OSError, NotImplementedError) as error:
                self.skipTest(str(error))
            line, files = self.collect('LICENSE')
            self.assertIn('unavailable', line)
            self.assertFalse(files)
            with self.assertRaisesRegex(ValueError, 'revision metadata'):
                crate_files(self.package, self.sources[0], self.hashes)

    def test_zip_uses_stable_metadata(self):
        (self.folder / 'LICENSE').write_bytes(b'Fixture')
        self.collect()
        archive = self.folder / 'crate-licenses.zip'
        first = archive.read_bytes()
        with zipfile.ZipFile(archive) as z:
            self.assertEqual(z.infolist()[0].date_time, (1980, 1, 1, 0, 0, 0))
        self.collect()
        self.assertEqual(first, archive.read_bytes())

    def test_linked_crate_root_rejected_before_enumeration(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = self.folder / 'linked'
            try:
                root.symlink_to(tmp, target_is_directory=True)
            except (OSError, NotImplementedError) as error:
                self.skipTest(str(error))
            self.package['manifest_path'] = str(root / 'Cargo.toml')
            with self.assertRaisesRegex(ValueError, 'Linked crate root'):
                self.collect('LICENSE')


if __name__ == '__main__':
    unittest.main()
