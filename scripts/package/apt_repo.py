"""Build a fresh flat APT repository offline. The caller owns GnuPG configuration."""
import argparse
from datetime import datetime, timedelta, timezone
from email.utils import format_datetime
from pathlib import Path
import re
import shutil
import subprocess as sp

from notices import output
from targets import LINUX


def stage(files, dest, signer, channel):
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
    dest.mkdir(parents=True, exist_ok=False)
    for f in files:
        shutil.copyfile(f, dest / ('readydrop_' + output('dpkg-deb', '-f', f, 'Version') + f'_{arch}.deb'))
    with (dest / 'Packages').open('wb') as stream:
        sp.run(['apt-ftparchive', 'packages', '.'], cwd=dest, stdout=stream, check=True)
    valid = format_datetime(datetime.now(timezone.utc) + timedelta(days=30), usegmt=True)
    index = sp.check_output(['apt-ftparchive', '-o', 'APT::FTPArchive::Release::Origin=ReadyDrop',
                             '-o', 'APT::FTPArchive::Release::Label=ReadyDrop-' + channel,
                             'release', '.'], cwd=dest)
    (dest / 'Release').write_bytes(('Valid-Until: ' + valid + '\n').encode() + index)
    def gpg(*args):
        sp.run(['gpg', '--batch', '--local-user', signer, *args], cwd=dest, check=True)
    gpg('--output', 'InRelease', '--clearsign', 'Release')
    gpg('--output', 'Release.gpg', '--armor', '--detach-sign', 'Release')
    gpg('--output', 'readydrop.gpg', '--export-options', 'export-minimal', '--export', signer)
    sp.run(['gpgv', '--keyring', str(dest.resolve() / 'readydrop.gpg'), 'InRelease'], cwd=dest, check=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('pages', type=Path)
    parser.add_argument('signer')
    parser.add_argument('deb', type=Path, nargs='+')
    parser.add_argument('--channel', choices=['internal', 'stable'], default='internal')
    a = parser.parse_args()
    stage(a.deb, a.pages / 'updates' / a.channel / output('dpkg-deb', '-f', a.deb[0], 'X-ReadyDrop-Target') / 'apt', a.signer, a.channel)
