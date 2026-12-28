#!/bin/bash
# Exercise signed metadata with inert packages before expensive builds.
set -euo pipefail
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export GNUPGHOME=$tmp/gpg
mkdir -m 700 "$GNUPGHOME"
gpg --batch --pinentry-mode loopback --passphrase '' --quick-generate-key 'CI fixture' rsa2048 sign 1d
signer=$(gpg --with-colons --list-keys | awk -F: '$1=="fpr"{print $10; exit}')
for arch in arm64 amd64; do
  target=linux-arm64
  if [[ $arch == amd64 ]]; then target=linux-x64; fi
  mkdir -p "$tmp/$arch/DEBIAN"
  cat > "$tmp/$arch/DEBIAN/control" <<EOF
Package: readydrop
Version: 0.1.0-202
Architecture: $arch
X-ReadyDrop-Target: $target
X-ReadyDrop-Channel: internal
Description: inert packaging fixture
Maintainer: QA <test@example.invalid>
EOF
  dpkg-deb --root-owner-group -b "$tmp/$arch" "$tmp/$arch.deb"
done
tool=scripts/package/apt_repo.py
python3 -B "$tool" "$tmp/pages" "$signer" "$tmp"/*.deb
pin=$(sha256sum "$tmp/pages/updates/internal/linux-arm64/apt/readydrop.gpg" | cut -d' ' -f1)
cli=(bash scripts/install/install.sh --dry-run internal "file://$tmp/pages" "$pin")
"${cli[@]}"
gpg --batch --pinentry-mode loopback --passphrase '' --quick-generate-key 'Successor' rsa2048 sign 40d
next=$(gpg --with-colons --list-keys Successor | awk -F: '$1=="fpr"{print $10; exit}')
prior=$tmp/pages/updates/internal/linux-arm64/apt
python3 -B "$tool" "$tmp/renew" "$signer" --next-key "$next" --renew "$prior" --keyring-sha256 "$pin"
bridge=$tmp/renew/updates/internal/linux-arm64/apt
newpin=$(sha256sum "$bridge/readydrop.gpg" | cut -d' ' -f1)
test "$newpin" != "$pin"
gpgv --keyring "$prior/readydrop.gpg" "$bridge/InRelease"
python3 -B "$tool" "$tmp/rotate" "$next" --renew "$bridge" --keyring-sha256 "$newpin"
rotated=$tmp/rotate/updates/internal/linux-arm64/apt
gpgv --keyring "$bridge/readydrop.gpg" "$rotated/InRelease"
if gpgv --keyring "$prior/readydrop.gpg" "$rotated/InRelease"; then exit 1; fi
cmp "$prior"/readydrop_*.deb "$rotated"/readydrop_*.deb
for dir in "$tmp"/pages/updates/internal/*/apt; do
  sed 's/^Valid-Until:.*/Valid-Until: Sun, 01 Jan 2023 00:00:00 GMT/' "$dir/Release" >"$tmp/expired"
  mv "$dir/InRelease" "$dir/original"
  gpg --batch --local-user "$signer" --output "$dir/InRelease" --clearsign "$tmp/expired"
done
if "${cli[@]}"; then exit 1; fi
for dir in "$tmp"/pages/updates/internal/*/apt; do mv "$dir/original" "$dir/InRelease"; done
if python3 -B "$tool" "$tmp/stable" "$signer" "$tmp/arm64.deb" --channel stable; then exit 1; fi
for f in "$tmp"/pages/updates/internal/*/apt/*.deb; do printf broken >> "$f"; done
if "${cli[@]}"; then exit 1; fi
if python3 -B "$tool" "$tmp/corrupt" "$signer" --renew "$prior" --keyring-sha256 "$pin"; then exit 1; fi
echo 'PASS isolated APT renewal, rotation, expiry, channel and payload checks'
