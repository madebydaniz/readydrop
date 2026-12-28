import os
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from targets import LINUX, native, check_elf


class NativePackage(unittest.TestCase):
    def test_hosts(self):
        for machine, target in [('x86_64', 'linux-x64'), ('aarch64', 'linux-arm64')]:
            self.assertEqual(native('linux', machine), target)
        for os_name, machine in [('linux', 'armv7l'), ('win32', 'ARM64'), ('darwin', 'x86_64')]:
            with self.assertRaises(ValueError):
                native(os_name, machine)

    @unittest.skipIf(os.name == 'nt', 'Linux permissions')
    def test_all_elf_even_unnamed_nested_cache_entries(self):
        for target, (_, cpu) in LINUX.items():
            with TemporaryDirectory() as tmp:
                root = Path(tmp)
                app = root / 'app'
                header = b'\x7fELF\x02\x01\x01'.ljust(18, b'\0')
                app.write_bytes(header + bytes([cpu]) + bytes(45))
                app.chmod(0o755)
                self.assertEqual(check_elf(root, target, {'app'}), ['app'])
                (root / 'nested').mkdir()
                extra = root / 'nested' / 'unknown'
                for bad in (header, header + bytes([245 - cpu]) + bytes(45)):
                    extra.write_bytes(bad)
                    with self.assertRaises(ValueError):
                        check_elf(root, target, {'app'})
                extra.unlink()
                app.chmod(0o644)
                with self.assertRaises(ValueError):
                    check_elf(root, target, {'app'})
