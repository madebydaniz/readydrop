# Develop ReadyDrop

[ReadyDrop](../../README.md) · [Guides](../README.md)

Use a native desktop and a separate OS test account for first launch. A debug executable can access the ordinary profile and system clipboard. Only use test files. Close other ReadyDrop instances before testing profile recovery.

## Prepare a checkout

Install Git, rustup with the [pinned toolchain](../../rust-toolchain.toml) (Rust 1.100.1, rustfmt and Clippy), Python 3 for repository checks and a recent Node.js with npm for preparing OCR. Cargo uses the committed lockfile. GPUI 0.3 supplies the UI. See [CI](../../.github/workflows/ci.yml) for the corresponding runners and exact tool installation.

- **Apple silicon** — Use Xcode with the macOS SDK, the Swift compiler and Metal tooling. Install FFmpeg and FFprobe together, for example through Homebrew's ffmpeg formula. Availability of on-device naming depends on the SDK and system.
- **Windows x64** — Use the MSVC Rust toolchain, Visual Studio C++ Build Tools, Windows SDK and PowerShell. Follow [the metadata step](../../.github/scripts/windows-ai.ps1) to obtain the pinned Microsoft.WindowsAppSDK.AI archive. Verify its checksum before extracting it. Set `READYDROP_WINDOWS_AI_METADATA` to its `metadata` directory in the build shell. The script writes to GitHub's environment file on CI. Do not expect a local shell to inherit it. Install both FFmpeg executables.
- **Ubuntu 24.04 amd64** — Install the native build toolchain and pkg-config. Use the CI package list for D-Bus, GTK 3, Fontconfig, FreeType, Wayland, xkbcommon, XCB and Vulkan. Additional test tools include Xvfb, xauth, xclip, xdotool, Python GI, 7zip, Pandoc, DejaVu fonts and FFmpeg. Use an actual graphical session for interactive work.

```sh
git clone --branch develop https://github.com/madebydaniz/readydrop.git
cd readydrop
node scripts/prepare-ocr.mjs
cargo build --locked
cargo run --locked
```

The [preparation script](../../scripts/prepare-ocr.mjs) needs network access and stages platform-specific files under `target/debug/ocr-runtime`. It downloads and checks the OCR runtime and bundled models. Repeat after cleaning the target directory or changing platforms. The app expects the runtime beside the executable in development. For a debug build without a bundled video runtime, set `READYDROP_FFMPEG_DIR` to the directory containing **both** programs or place them on PATH. An incomplete explicit directory can prevent discovery. Distribution builds use checked resources. End users should not need a development toolchain for an installed build.

## Checks

```sh
cargo fmt --all --check
python3 .github/scripts/check_ui.py
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 .github/scripts/test_advisories.py
```

Set `RD_OCR_TEST=1` and `RD_VIDEO_TEST=1` in the test environment to exercise prepared local runtimes as in CI. Start with a focused filter, for example `cargo test --locked --lib onboarding::`. Inspect ignored tests before running them. Some use the real desktop, system clipboard or Trash. For the advisory process see [dependency review](dependencies.md). A green push workflow can skip the pull request advisory job. For native validation repeat file drop, clipboard, dialog dismissal, cancellation and restart on the target OS.

## Where a change belongs

| Area | Responsibility |
| --- | --- |
| [Application](../../src/app.rs) · [shelves](../../src/shelf.rs) | Launch, profile ownership, window identity, items and recovery |
| [UI](../../src/ui/components/) · [platform](../../src/platform/) | Typed controls, palette, focus and layout versus OS services |
| [Processing](../../src/flow/) | Source validation, step inputs, execution, progress and publication |
| [Transfers](../../src/transfer/) · [archives](../../src/archive/) | Destination conflicts, filesystem operations, staging and credentials |
| [Settings](../../src/settings/) · [localization](../../src/i18n.rs) | Stored defaults, Fluent catalogs and fallback |
| [Updates](../../src/updates.rs) | Availability, consent, native adapters and busy state |

Use [the profile guide](profile.md) before changing any persisted representation. Add matching keys under [locales](../../locales/), test fallback and bidirectional text, then update [the guide index](../README.md). Keep [update trust](index.md) separate from the build loop.

## Notices

ReadyDrop is [MIT licensed](../../LICENSE). This does not relicense its dependencies, models or helper binaries. Review [the packaging notes](../../scripts/package/README.md) and the [notice tests](../../scripts/package/test_notices.py) for the exact artifacts. Acknowledgements depend on the resources present in the build. Credits include GPUI, Tesseract, PDFium, FFmpeg and the Rust crates in [Cargo.toml](../../Cargo.toml).
