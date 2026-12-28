#!/bin/bash
# Keep the signing identity out of the runner's delivery tree.
set -euo pipefail
test "$CI_RUNNER_TYPE" = github-hosted
trap 'gpgconf --kill gpg-agent; rm -rf -- "$root"' EXIT
root="$(mktemp -d)"
export GNUPGHOME="$root/gpg"
mkdir -m 700 "$GNUPGHOME"
gpg --batch --pinentry-mode loopback --passphrase '' --quick-generate-key \
  'ReadyDrop ephemeral integration fixture' rsa3072 sign 35d
fingerprint="$(gpg --with-colons --list-keys | awk -F: '$1=="fpr"{print $10;exit}')"
new_files=(target/candidate/delivery/*.deb)
old_files=(target/baseline/delivery/*.deb)
test "${#new_files[@]}" -eq 1
test "${#old_files[@]}" -eq 1
candidate=${new_files[0]}
baseline=${old_files[0]}
target=$(dpkg-deb -f "$candidate" X-ReadyDrop-Target)
arch=$(dpkg --print-architecture)
test "$(dpkg-deb -f "$candidate" Architecture)" = "$arch"
test "$(dpkg-deb -f "$baseline" Architecture)" = "$arch"
dpkg --compare-versions "$(dpkg-deb -f "$candidate" Version)" gt "$(dpkg-deb -f "$baseline" Version)"
for deb in "$candidate" "$baseline"; do
  dpkg-deb -I "$deb"
  dpkg-deb -c "$deb" | awk '$2!="root/root" {exit 1}'
done
lab="$PWD/target/repository"
python3 -B scripts/package/apt_repo.py "$lab" "$fingerprint" "$candidate"
repo="$lab/updates/internal/$target/apt"
python3 -B scripts/package/apt_repo.py "$root/downgrade" "$fingerprint" "$baseline"
cmp "$candidate" "$repo"/readydrop_*.deb
cp scripts/install/install.sh "$lab/"
shasum -a 256 "$lab"/install.sh "$repo"/readydrop.gpg
# The minimal installation has already run offline. Add the optional update service separately.
docker build -t installed-upgrade - <<'DOCKER'
FROM installed
USER root
RUN DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends packagekit-tools packagekit
DOCKER
docker run --rm -u root --network none -v "$lab:/lab:ro" -v "$root/downgrade:/prior:ro" -v "$PWD/$baseline:/old.deb:ro" \
  -v "$PWD/.github/scripts/test-install.sh:/test-install.sh:ro" installed-upgrade bash /test-install.sh
# Prove damage to the detached metadata is rejected without damaging the tested repo.
cp "$repo/Release" "$root/Release"
printf '\nBroken: 1\n' >> "$root/Release"
if gpgv --keyring "$repo/readydrop.gpg" "$repo/Release.gpg" "$root/Release"; then exit 1; fi
echo 'Altered release rejected'
