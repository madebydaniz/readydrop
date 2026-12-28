"""Keep unsupported channels and reconstructed builds out of production."""
from argparse import ArgumentParser
import os
from pathlib import Path
from unittest import TestCase
from unittest.mock import patch
import subprocess as sp
import sys
import updates


class Baseline(TestCase):
    def config(self, *args):
        p = ArgumentParser()
        updates.options(p)
        with patch.dict(os.environ):
            return updates.configure(p.parse_args(args), '0.1.0', 'linux-arm64')

    def test_isolated_predecessor(self):
        site = ['--site', 'https://qa.invalid']
        before = self.config('--qa-baseline', *site)
        after = self.config(*site)
        self.assertEqual(before['build'] + 1, after['build'])
        self.assertEqual(before['target'], after['target'])
        self.assertEqual(before['channel'], 'internal')
        for args in [[], ['--channel', 'stable', *site], ['--test-build', '202', *site]]:
            with self.assertRaises(SystemExit):
                self.config('--qa-baseline', *args)

    def test_bootstrap(self):
        if sys.platform != 'linux':
            return
        script = Path(__file__).parents[1] / 'install/install.sh'
        self.assertIn('ReadyDrop installer', sp.check_output(['bash', script, '--version'], text=True))
        for url in ['http://example.org', 'https://u@host', 'file:///tmp/../etc', 'https://host/x\nTypes:']:
            with self.subTest(url=url):
                self.assertNotEqual(sp.call(['bash', script, '--dry-run', 'internal', url, '0'*64]), 0)
