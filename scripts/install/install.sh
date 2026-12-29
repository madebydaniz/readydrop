#!/usr/bin/env bash
# Run as the desktop user. The independently pinned key authenticates only this source.
set -euo pipefail
export LC_ALL=C PATH=/usr/sbin:/usr/bin:/sbin:/bin
unset APT_CONFIG
die() { printf 'ReadyDrop: %s\n' "$*" >&2; exit 1; }
dry=no
enroll=no
case ${1:-} in
  --version) echo 'ReadyDrop installer 1'; exit 0 ;;
  --dry-run) dry=yes; shift ;;
  --enroll-only) enroll=yes; shift ;;
esac
[[ $# == 3 ]] || die 'usage: install.sh [--dry-run|--enroll-only] internal|stable BASE_URL KEYRING_SHA256'
channel=$1 base=${2%/} pin=$3
[[ $channel == internal || $channel == stable ]] || die 'unknown channel'
[[ $pin =~ ^[0-9a-f]{64}$ ]] || die 'supply a trusted SHA-256 of the repository keyring'
[[ $base =~ ^https://[a-zA-Z0-9.-]+(:[0-9]+)?(/[a-zA-Z0-9._/-]+)?$ ||
   ( $channel == internal && $base =~ ^file:///[a-zA-Z0-9._/-]+$ ) ]] || die 'invalid repository URL'
[[ $base != *'/../'* && $base != */.. ]] || die 'invalid path'
# shellcheck source=/dev/null
. /etc/os-release
[[ $ID == ubuntu && $VERSION_ID == 24.04 ]] || die 'requires Ubuntu 24.04'
arch=$(dpkg --print-architecture)
case "$arch/$(uname -m)" in
  amd64/x86_64) target=linux-x64 ;;
  arm64/aarch64) target=linux-arm64 ;;
  *) die "unsupported system architecture $arch" ;;
esac
url="$base/updates/$channel/$target/apt"
current=$(dpkg-query -W -f='${Version}' readydrop 2>/dev/null || :)
printf 'ReadyDrop %s (%s) • installed %s\n' "$channel" "$target" "${current:-none}"
if [[ -n $current ]]; then
  [[ $(dpkg-query -W -f='${X-ReadyDrop-Channel}' readydrop) == "$channel" ]] || die 'refusing channel switch'
fi
tmp=$(mktemp -d /tmp/readydrop.XXXXXXXX)
trap 'rm -rf -- "$tmp"' EXIT
trap 'exit 1' INT TERM HUP
cd "$tmp"
key=/etc/apt/keyrings/readydrop-$channel.gpg
list=/etc/apt/sources.list.d/readydrop.sources
prefs=/etc/apt/preferences.d/readydrop
fetch() {
  printf 'Retrieving %s\n' "$1"
  case $base in
    file:*) cp -- "${url#file://}/$1" "$2" ;;
    *)
      if command -v curl >/dev/null; then
        curl -q --proto '=https' --proto-redir '=https' -fL --retry 3 --connect-timeout 15 \
          --max-time 600 --progress-bar "$url/$1" -o "$2"
      elif command -v wget >/dev/null; then
        wget --no-config --max-redirect=0 --tries=4 --timeout=15 --progress=bar:force \
          ${SSL_CERT_FILE:+--ca-certificate="$SSL_CERT_FILE"} -O "$2" "$url/$1"
      else
        die 'HTTPS installation requires curl or wget. Use a verified DEB instead.'
      fi ;;
  esac
}
verify() { printf '%s  %s\n' "$1" "$2" | sha256sum --check -; }
fetch readydrop.gpg keyring
verify "$pin" keyring
fetch InRelease InRelease
gpgv --keyring "$tmp/keyring" --output Release InRelease
field() { awk -v key="$1:" '$1 == key {print $2}' "$2"; }
[[ $(field Origin Release) == ReadyDrop && $(field Label Release) == ReadyDrop-$channel &&
   $(field Architectures Release) == "$arch" ]] || die 'wrong channel or architecture'
valid=$(sed -n 's/^Valid-Until: //p' Release)
issued=$(sed -n 's/^Date: //p' Release)
[[ -n $issued && -n $valid ]] || die 'missing repository validity period'
now=$(date +%s)
expiry=$(date -d "$valid" +%s)
start=$(date -d "$issued" +%s)
(( start <= now + 10 && expiry > now && expiry <= start + 31*86400 )) || die 'stale or future repository'
fetch Packages Packages
sum=$(awk '/^SHA256:/ {on=1; next} /^[^ ]/ {on=0} on && $3=="Packages" {print $1}' Release)
[[ $sum =~ ^[a-f0-9]{64}$ ]] || die 'missing Packages checksum'
verify "$sum" Packages
best=
while read -r version; do
  [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+-[0-9]+$ ]] || die 'invalid version'
  if [[ -z $best ]] || dpkg --compare-versions "$version" gt "$best"; then best=$version; fi
done < <(field Version Packages)
[[ -n $best ]] || die 'no compatible package'
if [[ -n $current ]] && dpkg --compare-versions "$current" gt "$best"; then die 'refusing downgrade'; fi
deb="readydrop_${best}_${arch}.deb"
awk -v v="$best" 'BEGIN{RS="";FS="\n"} {for(i=1;i<=NF;i++) if($i=="Version: "v)print}' Packages >record
sum=$(field SHA256 record)
[[ $sum =~ ^[a-f0-9]{64}$ && $(field Package record) == readydrop && $(field Architecture record) == "$arch" ]] || die 'invalid package record'
fetch "$deb" "$deb"
verify "$sum" "$deb"
for pair in "Package readydrop" "Version $best" "Architecture $arch" "X-ReadyDrop-Channel $channel" "X-ReadyDrop-Target $target"; do
  [[ $(dpkg-deb -f "$deb" "${pair%% *}") == "${pair#* }" ]] || die "unexpected ${pair%% *}"
done
printf 'Types: deb\nURIs: %s\nSuites: ./\nArchitectures: %s\nSigned-By: %s\nCheck-Valid-Until: yes\n' "$url" "$arch" "$key" >source
printf 'Package: readydrop\nPin: release o=ReadyDrop,l=ReadyDrop-%s\nPin-Priority: 990\n\nPackage: *\nPin: release o=ReadyDrop\nPin-Priority: -1\n' "$channel" >policy
[[ ! -e $list ]] || cmp -s source "$list" || die 'different source already enrolled'
[[ ! -e $prefs ]] || cmp -s policy "$prefs" || die 'different pinning policy already installed'
if [[ $enroll == yes ]]; then
  [[ -n $current && $(dpkg-query -W -f='${db:Status-Status}' readydrop) == installed ]] || die 'install a matching DEB first'
  echo "ReadyDrop $best verified. Will enroll $url with administrator privileges. No package installation."
else
  echo "ReadyDrop $best verified. Will enroll $url and install using apt-get with administrator privileges."
fi
[[ $dry == no ]] || { echo 'Dry run complete. No system changes.'; exit; }
admin=()
if (( EUID != 0 )); then admin=(sudo); fi
"${admin[@]}" install -d -m 755 /etc/apt/keyrings
"${admin[@]}" install -m 644 keyring "$key"
"${admin[@]}" install -m 644 policy "$prefs"
"${admin[@]}" install -m 644 source "$list"
"${admin[@]}" apt-get -o APT::Update::Error-Mode=any -o Dir::Etc::sourcelist="$list" -o Dir::Etc::sourceparts=- update
if [[ $enroll == yes ]]; then
  echo "Source enrolled. Open Check for Updates to upgrade $current."
  exit 0
fi
if [[ $best == "$current" && $(dpkg-query -W -f='${db:Status-Status}' readydrop) == installed ]]; then
  echo 'Already installed.'
else
  "${admin[@]}" apt-get --no-remove install -y "$tmp/$deb"
fi
[[ $(dpkg-query -W -f='${Version}' readydrop) == "$best" && -x /opt/readydrop/readydrop ]] || die 'installation incomplete'
echo "ReadyDrop $best installed. Launch it as your desktop user."
