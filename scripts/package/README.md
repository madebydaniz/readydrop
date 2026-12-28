# Internal installers

Use a full, clean checkout of the intended revision. Build tools require Python 3.11+, Cargo with the pinned Rust toolchain, Node, curl and tar. The installed app needs none of those installed by the user. Package version comes from Cargo. Build numbers are allocated in `release.json`. See the [publisher guide](../../docs/development/index.md) for native update clients, feeds and key custody. Use a fresh output directory and a space-free helper build path.

## macOS arm64

Use Xcode with the macOS SDK, CMake, make and pkg-config. The deployment floor in the bundle is macOS 14. Test the lowest version separately.

```sh
python3 -m pip install --require-hashes -r scripts/package/dmg/requirements.txt
python3 scripts/package/sources.py /tmp/rd
bash scripts/package/video.sh /tmp/rd
python3 -B scripts/package/build.py /tmp/rd target/candidate --qa
```

The two pinned Python helpers write Finder metadata during the macOS build only. Both supplied wallpapers have 1× and 2× representations. Finder uses one background per volume. The default is Light. The build reopens the compressed image to verify the view and signed bundle before any image signing.

Open the DMG and drag ReadyDrop.app to Applications, or use a writable per-user Applications folder. Quit before replacing the bundle. Remove only the app to uninstall. The default signature is local ad hoc. On an authorized signing host set RD_DEVELOPER_ID to the Developer ID Application identity and RD_NOTARY_PROFILE to a previously configured notarytool keychain profile. The script signs the nested executables, app and image, submits the DMG, staples it and validates the ticket. Public trust requires separate verification. Never disable Gatekeeper.

## Ubuntu 24.04 amd64

Use the development packages in candidate.yml, a C/C++ toolchain, CMake, pkg-config, make and NASM. Run the same three commands as for macOS. Install with `sudo apt install ./target/candidate/delivery/*.deb`, then use the desktop entry as a regular user. Remove with `sudo apt remove readydrop`. Requires the package's GTK 3, DBus, XKB, Wayland/XCB, font and Vulkan libraries and a working graphics driver. X11 and Wayland require a desktop session. Native Wayland window positioning and drag depend on the compositor. Xvfb checks only X11. OS file dialogs and credentials may also need a portal and a running Secret Service.

## Windows x64

The per-user Inno Setup installer uses the identity in Package.appxmanifest and targets Windows 10 build 19041 or newer. It supplies a Start Menu entry and an Installed Apps uninstaller. Run Setup again to update. This format avoids requiring a test certificate or an App Runtime framework install. The existing CI MSIX layout validation remains separate. Optional Windows AI naming requires MSIX identity and falls back to counts in the per-user package.

Build helpers on Ubuntu as above with the additional g++-mingw-w64-x86-64-posix package and `bash scripts/package/video.sh /tmp/rd windows`. Transfer /tmp/rd/sources and /tmp/rd/video-runtime to target/helpers on Windows. Use an x64 Visual Studio developer shell with the Windows SDK and Inno Setup 6. The optional AI metadata preparation script in .github/scripts/windows-ai.ps1 pins its NuGet input for CI.

```powershell
python -B scripts/package/build.py target/helpers target/candidate --qa
```

On an authorized signing host set RD_SIGN_THUMBPRINT and RD_TIMESTAMP_URL to select an installed certificate and timestamp service. SignTool verifies the signed binaries and installer. Do not put credentials in the workflow.

## Runtime and evidence

Release builds resolve only adjacent resources, using Contents/Resources on macOS. Developer runs without a package may use READYDROP_FFMPEG_DIR or host tools. New models, removal markers and user data live under the existing ReadyDrop local data folder. Uninstallers do not target that folder.

Keep the installer, matching Video-Sources.zip, notices, runtime.json and SHA256SUMS together. The FFmpeg pair runs as separate GPL-2.0-or-later executables with x264 and x265 enabled. The source archive includes the exact inputs and rebuild scripts. See [FFmpeg licensing](https://ffmpeg.org/legal.html). No project license change is implied. Notices and license inventory are available from About.

The optional QA directory is separate from the installer. Run `python3 target/candidate/qa/smoke.py /path/to/installed/resources` and repeat with `--online-language`. The QA executable runs Rust tests through the product code against the installed runtimes using temporary directory links. The shelf tests use GPUI test windows. The ordinary executable lifecycle check is separate. Only use --launch on a disposable Linux desktop or a hosted Windows runner.

The Internal candidate workflow requires an age public recipient in RD_CANDIDATE_RECIPIENT. Set it only for the internal build window. Keep the private identity outside Git and Actions. The workflow uses Go 1.26.12 to build age 1.4.0 for encrypted handoff. These tools run on the packaging host only. Each job tests the recipient before compiling and encrypts the delivery before upload, with three-day retention. After downloading, decrypt with `age -d -i /private/key -o candidate.tar candidate.tar.age`, extract into a private directory and verify SHA256SUMS. Check the matching smoke job independently. No release is created.
