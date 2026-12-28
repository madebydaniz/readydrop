"""Build a fresh flat APT repository offline. The caller owns GnuPG configuration."""
import argparse
import hashlib
from datetime import datetime, timedelta, timezone
from email.utils import format_datetime
from pathlib import Path
import re
import shutil
import subprocess as sp

from notices import digest, output
from targets import LINUX


def renew(directory, pin, channel):
    # A scheduler supplies the approved keyring hash, never a key from the feed alone.
    key = directory.resolve() / 'readydrop.gpg'
    if hashlib.sha256(key.read_bytes()).hexdigest() != pin:
        raise ValueError('Untrusted prior keyring')
    release = sp.check_output(['gpgv', '--keyring', key, '--output', '-', directory / 'InRelease'])
    if release != (directory / 'Release').read_bytes():
        raise ValueError('Prior Release mismatch')
    sp.run(['gpgv', '--keyring', key, directory / 'Release.gpg', directory / 'Release'], check=True)
    index = (directory / 'Packages').read_bytes()
    block = release.decode().split('SHA256:\n', 1)[1].split('\nSHA', 1)[0]
    rows = [r.split() for r in block.splitlines() if r.endswith(' Packages')]
    if rows != [[hashlib.sha256(index).hexdigest(), str(len(index)), 'Packages']]:
        raise ValueError('Prior index mismatch')
    result = []
    for record in index.decode().strip().split('\n\n'):
        fields = dict(line.split(': ', 1) for line in record.splitlines()
                      if not line.startswith(' ') and ': ' in line)
        name = fields['Filename'].removeprefix('./')
        if not re.fullmatch(r'readydrop_[0-9.]+-[0-9]+_(amd64|arm64)\.deb', name):
            raise ValueError('Unexpected prior filename')
        path = directory / name
        if (path.is_symlink() or digest(path) != fields['SHA256'] or
                output('dpkg-deb', '-f', path, 'X-ReadyDrop-Channel') != channel):
            raise ValueError('Prior package mismatch')
        result.append(path)
    return result


def stage(files, dest, signer, channel, next_key=None):
    if not re.fullmatch('[A-F0-9]{40,64}', signer) or not 1 <= len(files) <= 2:
        raise ValueError('Use a full signing fingerprint and one or two DEBs')
    if sum(f.stat().st_size for f in files) > 400_000_000:
        raise ValueError('APT payload exceeds 400 MB budget')
    target = output('dpkg-deb', '-f', files[0], 'X-ReadyDrop-Target')
    arch = LINUX[target][0]
    versions = set()
    for f in files:
        fields = {k: output('dpkg-deb', '-f', f, k) for k in (
            'Package', 'Architecture', 'X-ReadyDrop-Channel', 'X-ReadyDrop-Target', 'Version')}
        if list(fields.values())[:4] != ['readydrop', arch, channel, target]:
            raise ValueError('Unexpected DEB identity')
        if fields['Version'] in versions or not re.fullmatch(r'[\d.]+-\d+', fields['Version']):
            raise ValueError('Invalid or repeated package version')
        versions.add(fields['Version'])
    keys = [signer]
    if next_key:
        if next_key == signer or not re.fullmatch('[A-F0-9]{40,64}', next_key):
            raise ValueError('Use a distinct full successor fingerprint')
        info = output('gpg', '--with-colons', '--fingerprint', next_key)
        if next_key not in [r.split(':')[9] for r in info.splitlines() if r.startswith('fpr:')]:
            raise ValueError('Unknown successor')
        keys.append(next_key)
    dest.mkdir(parents=True, exist_ok=False)
    for f in files:
        shutil.copyfile(f, dest / ('readydrop_' + output('dpkg-deb', '-f', f, 'Version') + f'_{arch}.deb'))
    with (dest / 'Packages').open('wb') as stream:
        sp.run(['apt-ftparchive', 'packages', '.'], cwd=dest, stdout=stream, check=True)
    valid = format_datetime(datetime.now(timezone.utc) + timedelta(days=30), usegmt=True)
    index = sp.check_output(['apt-ftparchive', '-o', 'APT::FTPArchive::Release::Origin=ReadyDrop',
                             '-o', 'APT::FTPArchive::Release::Label=ReadyDrop-' + channel,
                             '-o', 'APT::FTPArchive::Release::Architectures=' + arch,
                             'release', '.'], cwd=dest)
    (dest / 'Release').write_bytes(('Valid-Until: ' + valid + '\n').encode() + index)
    def gpg(*args):
        sp.run(['gpg', '--batch', '--local-user', signer, *args], cwd=dest, check=True)
    gpg('--output', 'InRelease', '--clearsign', 'Release')
    gpg('--output', 'Release.gpg', '--armor', '--detach-sign', 'Release')
    gpg('--output', 'readydrop.gpg', '--export-options', 'export-minimal', '--export', *keys)
    for args in (['InRelease'], ['Release.gpg', 'Release']):
        sp.run(['gpgv', '--keyring', str(dest.resolve() / 'readydrop.gpg'), *args], cwd=dest, check=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('pages', type=Path)
    parser.add_argument('signer')
    parser.add_argument('deb', type=Path, nargs='*')
    parser.add_argument('--renew', type=Path, help='previous approved flat repository')
    parser.add_argument('--keyring-sha256')
    parser.add_argument('--next-key', help='include this public successor during rotation')
    parser.add_argument('--channel', choices=['internal', 'stable'], default='internal')
    a = parser.parse_intermixed_args()
    if a.renew:
        if a.deb or not a.keyring_sha256:
            parser.error('Renew requires an independently pinned keyring and no new packages')
        a.deb = renew(a.renew, a.keyring_sha256, a.channel)
    if not a.deb:
        parser.error('No approved input packages')
    groups = {}
    for deb in a.deb:
        target = output('dpkg-deb', '-f', deb, 'X-ReadyDrop-Target')
        if target not in LINUX:
            raise ValueError('Not a supported Linux target')
        groups.setdefault(target, []).append(deb)
    for target, packages in groups.items():
        stage(packages, a.pages / 'updates' / a.channel / target / 'apt', a.signer, a.channel, a.next_key)
