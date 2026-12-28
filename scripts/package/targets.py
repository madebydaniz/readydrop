"""Native package identity and architecture checks, independent of file extensions."""
import platform
import sys

LINUX = {'linux-x64': ('amd64', 62), 'linux-arm64': ('arm64', 183)}


def native(os_name=sys.platform, machine=None):
    cpu = (machine or platform.machine()).lower()
    target = {
        ('darwin', 'arm64'): 'macos-arm64',
        ('win32', 'amd64'): 'windows-x64',
        ('linux', 'x86_64'): 'linux-x64',
        ('linux', 'aarch64'): 'linux-arm64',
    }.get((os_name, cpu))
    if not target:
        raise ValueError(f'Unsupported native package host {os_name}/{cpu}')
    return target


def check_elf(root, target, required):
    expected = LINUX[target][1]
    binaries = []
    for path in sorted(root.rglob('*')):
        if path.is_symlink():
            raise ValueError(f'Unexpected symlink {path}')
        if not path.is_file():
            continue
        with path.open('rb') as stream:
            header = stream.read(64)
        name = path.relative_to(root).as_posix()
        if header.startswith(b'\x7fELF'):
            if (len(header) != 64 or header[4:7] != bytes([2, 1, 1])
                    or int.from_bytes(header[18:20], 'little') != expected):
                raise ValueError(f'Unexpected ELF architecture for {target}: {name}')
            binaries.append(name)
        elif name.endswith(('.so', '.node')) or '.so.' in name or name in required:
            raise ValueError(f'Not ELF: {name}')
        if name in required and path.stat().st_mode & 0o111 != 0o111:
            raise ValueError(f'Not executable by ordinary users: {name}')
    if set(required) - set(binaries):
        raise ValueError('Missing mandatory native runtime')
    return binaries
