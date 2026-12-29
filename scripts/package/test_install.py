"""Keep unsupported channels and reconstructed builds out of production."""
from argparse import ArgumentParser
import os
from pathlib import Path
from unittest import TestCase
from unittest.mock import patch
import shutil
import subprocess as sp
import sys
import tempfile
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

    def test_wget_only_host(self):
        if os.name == 'nt':
            self.skipTest('requires Bash')
        script = (Path(__file__).parents[1] / 'install/install.sh').read_text()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name, response in [('dpkg', 'echo arm64'), ('uname', 'echo aarch64'),
                                   ('wget', 'echo "wget $*"; exit 42')]:
                tool = root / name
                tool.write_text(f'#!/bin/sh\n{response}\n')
                tool.chmod(0o755)
            for tool in ('mktemp', 'rm'):
                (root / tool).symlink_to(shutil.which(tool))
            # Isolate the simulated OS and tool inventory without changing the shipped PATH.
            body = script.replace('. /etc/os-release', 'ID=ubuntu VERSION_ID=24.04').replace(
                'PATH=/usr/sbin:/usr/bin:/sbin:/bin', 'PATH="$BIN"')
            args = ['bash', '-c', body, 'installer', '--dry-run', 'internal', 'https://qa.invalid', '0'*64]
            def run():
                return sp.run(args, env=dict(os.environ, BIN=tmp), capture_output=True, text=True)
            result = run()
            self.assertEqual(result.returncode, 42, result.stderr)
            self.assertIn('--max-redirect=0', result.stdout)
            self.assertIn('https://qa.invalid/updates/internal/linux-arm64/apt/readydrop.gpg', result.stdout)
            (root / 'wget').unlink()
            self.assertIn('curl or wget', run().stderr)

    def test_bootstrap(self):
        if sys.platform != 'linux':
            return
        script = Path(__file__).parents[1] / 'install/install.sh'
        self.assertIn('ReadyDrop installer', sp.check_output(['bash', script, '--version'], text=True))
        for url in ['http://example.org', 'https://u@host', 'file:///tmp/../etc', 'https://host/x\nTypes:']:
            with self.subTest(url=url):
                self.assertNotEqual(sp.call(['bash', script, '--dry-run', 'internal', url, '0'*64]), 0)
