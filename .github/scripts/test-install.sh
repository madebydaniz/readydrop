#!/bin/bash
# Called in a disposable Ubuntu container with an ephemeral, file-only repository.
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
[[ $(id -u) == 0 && -f /.dockerenv && $PWD == /home/qa ]]
echo 'APT::Install-Recommends "false";' >/etc/apt/apt.conf.d/99-disposable-qa
arch=$(dpkg --print-architecture)
repos=(/lab/updates/internal/*/apt)
test "${#repos[@]}" -eq 1
repo=${repos[0]}
pin=$(sha256sum "$repo/readydrop.gpg" | cut -d' ' -f1)
cli=(bash /lab/install.sh internal file:///lab "$pin")
script=$(sha256sum /lab/install.sh | cut -d' ' -f1)
reject() {
  if "$@" >/tmp/failure 2>&1; then echo 'Expected rejection' >&2; exit 1; fi
  tail -3 /tmp/failure
}
install=/opt/readydrop
profile=/home/qa/.local/share/ReadyDrop
test ! -e "$profile"
dpkg --purge readydrop
test ! -e "$install/readydrop"
cp -R /lab /bad
chmod -R u+w /bad
bads=(/bad/updates/internal/*/apt)
test "${#bads[@]}" -eq 1
bad=${bads[0]}
reject bash /lab/install.sh internal file:///lab "$(printf '%064d' 0)"
reject bash /lab/install.sh stable file:///lab "$pin"
reject bash /lab/install.sh internal file:///unavailable "$pin"
broken=(bash /lab/install.sh internal file:///bad "$pin")
for part in InRelease Packages "$(basename "$bad"/readydrop_*.deb)"; do
  printf 'damage' >"$bad/$part"
  reject "${broken[@]}"
  cp "$repo/$part" "$bad/$part"
done
test ! -f /etc/apt/sources.list.d/readydrop.sources
bash /lab/install.sh --dry-run internal file:///lab "$pin"
test ! -f /etc/apt/sources.list.d/readydrop.sources
( set -eu; cd /lab; printf '%s  install.sh\n' "$script" | sha256sum -c -; bash ./install.sh internal file:///lab "$pin" )
test "$(dpkg-query -W -f='${Architecture}' readydrop)" = "$arch"
reject bash /lab/install.sh --dry-run internal file:///prior "$pin"
grep 'refusing downgrade' /tmp/failure
dpkg --purge readydrop
rm /etc/apt/sources.list.d/readydrop.sources /etc/apt/preferences.d/readydrop /etc/apt/keyrings/readydrop-internal.gpg
dpkg --install /old.deb
old=$(dpkg-query -W -f='${Version}' readydrop)
start() {
  runuser -u qa -- env HOME=/home/qa XDG_DATA_HOME=/home/qa/.local/share XDG_RUNTIME_DIR=/home/qa/run dbus-run-session -- xvfb-run -a bash -ec '
    /opt/readydrop/readydrop &
    pid=$!
    trap "kill $pid; wait $pid || true" EXIT
    timeout 60 xdotool search --sync --onlyvisible --pid "$pid"
    test -s "$XDG_DATA_HOME/ReadyDrop/installation-id"
    kill -0 "$pid"
  '
}
start
sha256sum "$profile/installation-id" >/tmp/profile.sha256
bash /lab/install.sh --enroll-only internal file:///lab "$pin"
test "$(dpkg-query -W -f='${Version}' readydrop)" = "$old"
apt-cache policy readydrop | grep ' Packages'
mkdir -p /run/dbus
dbus-uuidgen --ensure
dbus-daemon --system --fork
pkcon backend-details
check_client() {
  runuser -u qa -- env HOME=/home/qa RD_EXPECT_APT="$1" /tmp/ReadyDropQA/rd-package-check \
    --ignored --exact platform::updates::apt::tests::installed_apt_check | tee /tmp/client.log
  grep '1 passed' /tmp/client.log
}
check_client "$(dpkg-deb -f "$repo"/readydrop_*.deb Version)"
"${cli[@]}"
new=$(dpkg-query -W -f='${Version}' readydrop)
dpkg --compare-versions "$new" gt "$old"
check_client ""
"${cli[@]}"
start
sha256sum -c /tmp/profile.sha256
dpkg --verify readydrop >/tmp/verify
test ! -s /tmp/verify
dpkg --remove readydrop
test ! -e /opt/readydrop/readydrop
sha256sum -c /tmp/profile.sha256
apt-get -y --no-install-recommends install readydrop
dpkg --purge readydrop
dpkg --install /old.deb
apt-get -y --only-upgrade install readydrop
test "$(dpkg-query -W -f='${Version}' readydrop)" = "$new"
sha256sum -c /tmp/profile.sha256
dpkg --purge readydrop
sha256sum -c /tmp/profile.sha256
echo "PASS $arch signed repository, bootstrap, real installed upgrade $old to $new and purge"
