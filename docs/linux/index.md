# Ubuntu installation and updates

[ReadyDrop documentation](../README.md) · [Update settings and backup](../shared/index.md)

Use Ubuntu 24.04 with a normal desktop user on amd64 or arm64. Use the architecture returned by `dpkg --print-architecture`. The app bundles the matching Node, PDFium and OCR workers, the three seed models, FFmpeg and ffprobe. APT resolves desktop libraries and drivers. Install additional language models from Settings. For integration with the desktop, keep the graphics driver, file chooser portal and Secret Service available.

Internal candidates are encrypted. There is no public repository. Verify the approved workflow run, source revision, target, archive and package checksums against the independent approval record before using any candidate. Use a disposable desktop for tests. Keep the matching Video-Sources.zip with the installer.

## Direct DEB

After verifying the downloaded file, run the following in a directory containing just one candidate for your architecture.

```sh
sudo apt-get install ./ReadyDrop-*-linux-*.deb
```

Open ReadyDrop in the desktop launcher. A direct installation does not enroll a repository. To upgrade manually, verify the next DEB and run the same command with the newer file. To opt in to updates, run the authenticated installer below with the same channel and an equal or newer build. Never register the internal and stable repositories together.

## Authenticated bootstrap

The QA operator supplies the SHA-256 of the installer script and repository keyring over the authenticated approval channel, independently of the files. A read-only QA snapshot at /lab supports offline package retrieval. OS dependencies may still need the Ubuntu repositories. Replace SCRIPT and KEY before running.

```sh
( set -eu; cd /lab; printf '%s  install.sh\n' SCRIPT | sha256sum -c -; bash ./install.sh internal file:///lab KEY )
```

For a dry run insert `--dry-run` before the channel. To enroll an installed DEB without upgrading it, use `--enroll-only` before the channel. Then check for updates from ReadyDrop. The installer checks the OS, host architecture, public keyring, signed Release date and expiry, channel, index and package checksums, identity and version before requesting privileges. It refuses to switch channels or install an earlier version. Re-running on the same release can enroll the source without reinstalling. The user explicitly opts in by running the command. Do not pipe a downloaded installer to sudo.

HTTPS installation uses curl or GNU Wget. Use a direct URL without redirects. If neither downloader is present, use the verified DEB.

Future production template only. Set BASE to the approved HTTPS origin with the installation script at install.sh and architecture-specific indexes under updates/stable. Obtain SCRIPT and KEY through a separate authenticated channel.

```sh
( set -eu; d=$(mktemp -d); trap 'rm -rf -- "$d"' EXIT; cd "$d"; case "${BASE:?}" in https://*) ;; *) exit 1 ;; esac; if command -v curl >/dev/null; then curl -q --proto '=https' -fS --retry 3 "$BASE/install.sh" -o install.sh; else wget --no-config --max-redirect=0 --tries=4 --timeout=15 -O install.sh "$BASE/install.sh"; fi; printf '%s  install.sh\n' "${SCRIPT:?}" | sha256sum -c -; bash ./install.sh stable "$BASE" "${KEY:?}" )
```

## Updates and removal

With PackageKit running, use Check for Updates, Download and Install. Approve the system prompt and restart. Without PackageKit, use `sudo apt-get update && sudo apt-get install --only-upgrade readydrop`. If a transfer stops, repeat the verified command. If dpkg reports interrupted configuration, review its diagnostic and run `sudo dpkg --configure -a` before retrying.

Use `sudo apt-get remove readydrop` to remove application files. The user profile remains. To leave a channel, remove its dedicated readydrop.sources, readydrop preferences and readydrop-CHANNEL.gpg files from /etc/apt/sources.list.d, /etc/apt/preferences.d and /etc/apt/keyrings after checking their ownership. Refresh APT. Remove a private offline snapshot only after unenrolling.
