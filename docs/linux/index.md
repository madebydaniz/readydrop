# Ubuntu Linux

[ReadyDrop](../../README.md) · [Guides](../README.md) · [All platforms](../README.md#platform-guides) · [Update settings and backup](../shared/index.md)

These instructions cover internal builds. No public installer or live update channel is available.

## First install

Use Ubuntu 24.04 on amd64 with a working graphical session. Install the trusted local DEB from its download directory. When the repository becomes available, prefer installing from that authenticated source.

```sh
sudo apt install ./ReadyDrop-*-linux-x64.deb
```

Open ReadyDrop from the desktop application launcher as a normal user. The package owns `/opt/readydrop` and the launcher. Apache, Node and FFmpeg services are unnecessary. X11 and Wayland behavior may differ. The compositor controls placement on Wayland.

## Enable the repository once

The repository has not been published. Obtain the correct channel URL from the distributor and independently verify the full public-key fingerprint before installing the key. Use a single channel. The URL ends with `/updates/internal/linux-x64/apt/` for internal builds or `/updates/stable/linux-x64/apt/` for stable builds.

```sh
# Set RD_APT_URL to the approved HTTPS repository URL before running.
curl -fSL "${RD_APT_URL:?}/readydrop.gpg" -o readydrop.gpg
gpg --show-keys --with-fingerprint readydrop.gpg
```

Stop on a mismatch. After verification, use a repository-specific keyring as described in [apt-secure](https://manpages.debian.org/trixie/apt/apt-secure.8.en.html).

```sh
sudo install -d -m 755 /etc/apt/keyrings
sudo install -m 644 readydrop.gpg /etc/apt/keyrings/readydrop.gpg
printf 'deb [arch=amd64 signed-by=/etc/apt/keyrings/readydrop.gpg] %s ./\n' "${RD_APT_URL:?}" | sudo tee /etc/apt/sources.list.d/readydrop.list
sudo apt update
apt-cache policy readydrop
```

## Updates and removal

With PackageKit available, a manual check refreshes package information. Automatic checks inspect the current package cache. Use **Download**, then **Install** and the system authorization prompt. Restart after installation. ReadyDrop does not ask for your password or overwrite package-owned files itself.

If PackageKit, its backend or the graphical authorization agent is unavailable, quit after jobs finish and run the fallback in Terminal. If no version is offered, verify the enabled source and its signature first.

```sh
sudo apt update && sudo apt install --only-upgrade readydrop
```

Remove the package with `sudo apt remove readydrop`. Remove the dedicated source list and keyring if no longer needed. Your profile remains under `$XDG_DATA_HOME/ReadyDrop` or `~/.local/share/ReadyDrop`.
