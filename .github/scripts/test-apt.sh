#!/bin/bash
# Disposable runner and container only. The lab key never signs published indexes.
set -euo pipefail
test "$CI_RUNNER_TYPE" = github-hosted
root="$(mktemp -d)"
export GNUPGHOME="$root/gpg"
mkdir -m 700 "$GNUPGHOME"
gpg --batch --pinentry-mode loopback --passphrase '' --quick-generate-key \
  'ReadyDrop ephemeral integration fixture' rsa2048 sign 1d
fingerprint="$(gpg --with-colons --list-keys | awk -F: '$1=="fpr"{print $10;exit}')"
version="$(python3 -c 'import json;print(json.load(open("scripts/package/release.json"))["build"]-1)')"
python3 -B scripts/package/build.py target/helpers "$root/base" --test-build "$version" \
  --test-profile "$root/ReadyDropLab" --site http://127.0.0.1:39581
python3 -B scripts/package/apt_repo.py "$root/pages" "$fingerprint" target/candidate/delivery/*.deb
repo="$root/pages/updates/internal/$(dpkg-deb -f target/candidate/delivery/*.deb X-ReadyDrop-Target)/apt"
cp "$root"/base/delivery/*.deb "$root/old.deb"
docker run --rm -u root --network none -v "$repo:/repo:ro" -v "$root/old.deb:/old.deb:ro" installed bash -ec '
  dpkg --install /old.deb
  old=$(dpkg-query -W readydrop | cut -f2)
  echo "deb [signed-by=/repo/readydrop.gpg] file:/repo ./" >/tmp/lab.list
  function lab_apt {
    apt-get -o Dir::Etc::sourcelist=/tmp/lab.list -o Dir::Etc::sourceparts=- "$@"
  }
  lab_apt update
  apt-cache -o Dir::Etc::sourcelist=/tmp/lab.list -o Dir::Etc::sourceparts=- policy readydrop | grep -F " Packages"
  lab_apt -y --only-upgrade install readydrop
  new=$(dpkg-query -W readydrop | cut -f2)
  dpkg --compare-versions "$new" gt "$old"
  echo "APT verified package upgrade $old to $new"
'
printf '\nBroken: 1\n' >> "$repo/Release"
if gpgv --keyring "$repo/readydrop.gpg" "$repo/Release.gpg" "$repo/Release"; then exit 1; fi
echo 'Altered release rejected'
