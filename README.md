<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/branding/banner-dark.webp"><source media="(prefers-color-scheme: light)" srcset="docs/branding/banner-light.webp"><img src="docs/branding/banner-light.webp" width="1200" alt="ReadyDrop icon and a floating shelf holding a photo and a document"></picture></p>

<h1 align="center">One shelf for files from every folder</h1>

<p align="center">Collect files from different apps on a floating shelf. Arrange them, prepare copies with built-in tools and drag the results into another app or folder.</p>

<p align="center" dir="ltr"><strong>English</strong> · <a href="docs/languages/README.de.md">Deutsch</a> · <a href="docs/languages/README.fa.md">فارسی</a></p>

<p align="center"><strong>In development</strong> · <kbd>Rust</kbd> <kbd>GPUI</kbd> <a href="LICENSE"><kbd>MIT</kbd></a></p>

<p align="center"><a href="#why-a-shelf">Overview</a> · <a href="#what-you-can-do">Features</a> · <a href="#screenshots">Screenshots</a> · <a href="#everyday-workflows">Workflows</a> · <a href="#get-started">Get started</a> · <a href="#documentation">Guides</a> · <a href="#build-from-source">Build</a> · <a href="#contribute">Contribute</a></p>

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/en/dark/hero.webp"><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/en/light/hero.webp"><img src="docs/screenshots/en/light/hero.webp" width="880" alt="Two ReadyDrop shelves on macOS, with two photos selected beside a PDF and video"></picture></p>

## Why a shelf?

An email needs a signed PDF from Downloads, two photos from a project folder and a screenshot from the clipboard. Drop each item on a shelf as you find it. You can change windows, check the selection and resize just the photos before attaching everything in one drag.

- **Stay organized.** Keep one shelf per task. Dock it when you need the space and pin it to come back tomorrow.
- **Check the handoff.** Preview names, review masks and compare file sizes before sharing.
- **Repeat a job.** Save the steps for the next set of receipts, photographs or clips.

<details>
<summary>Watch two photos get compressed on the shelf</summary>

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="docs/screenshots/en/dark/compress.webp">
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/screenshots/en/light/compress.webp">
    <source media="(prefers-color-scheme: dark)" srcset="docs/animations/image-batch-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset="docs/animations/image-batch-light.webp">
    <img src="docs/screenshots/en/light/compress.webp" width="520" alt="Two photos selected on a mixed shelf, compression settings, file sizes and the updated shelf">
  </picture>
</p>

</details>

## What you can do

### Collect and organize

- [Floating shelves](docs/features/shelves.md) — On macOS shake a dragged file, hold a configured modifier or use a shortcut. Move shelves between displays, sort previews in a grid or list, and drag all or selected items. Name and color each shelf, use local name suggestions where available, dock at an edge or restore a pinned or recent collection.
- [Clipboard](docs/features/clipboard.md) — Paste files, transparent screenshots, web links and multiline notes. Choose the destination shelf or combine readable text. On macOS, you can also copy paths from a shelf containing only external files. A collected link stays a link.
- [File management](docs/features/file-management.md) — Open, reveal or inspect files. Copy or move them, resolve name conflicts and preview batch renames with counters, dates or text replacement. Removing a reference and moving a file to Trash have different effects.

### Prepare documents and media

- [Photos](docs/features/images.md) — Limit width, height or long edge, convert transparent images, adjust JPEG quality, compare compression results and remove selected metadata such as GPS, dates, camera or author details.
- [PDFs](docs/features/pdf.md) — Arrange images and PDFs, set margins and page fit, merge documents, recompress streams losslessly or add searchable text to scans.
- [PDF to Word](docs/features/pdf.md#edit-a-pdf-in-word) — Make one editable DOCX per PDF with local text recognition for scans. Check the reconstructed layout, reading order and numbers against the original.
- [Text recognition](docs/features/ocr.md) — Extract existing PDF text or recognize pictures locally, combine installed languages, manage packs and copy the result. Persian OCR is experimental. Check mixed text, digit recognition and reading order.
- [Markdown](docs/shared/markdown.md) — Turn PDFs, Word documents or Excel sheets into editable text. Choose PDF recognition and visible, hidden or individual sheets as appropriate.
- [Smart Redaction](docs/shared/smart-redaction.md) — Review suggested email addresses, phone and card numbers, IBANs, IP addresses, credentials and passwords. Add literal or regex matches, mark text or draw masks. Zoom in, resolve overlapping masks and partial numbers, compare both views and confirm each file or PDF page.
- [Video](docs/features/video.md) — Convert, compress, fit a size limit, resize, crop, remove supported tags, add text or logo watermarks, change speed, mute, create GIFs or map HDR to SDR. Check frame previews and before/after sizes. Encoders and hardware acceleration depend on the runtime.
- [Archives](docs/features/archives.md) — Review content, choose compression and exclude files by pattern. Use AES-256 with a manual or saved password. ZIP names remain visible. In 7z you can encrypt names too.

### Repeat and personalize

- [Workflows](docs/features/workflows.md) — Pick inputs for each step, reuse earlier outputs, keep intermediate files and save a recipe. Change settings for the app, one shelf or just this run. Track progress, cancel and retry failed work without repeating completed outputs in the same run.
- [Video automation](docs/features/automation.md) — Save a video preset and apply it to new clips on a shelf or in a watched folder. Automatic copies go beside their sources.
- [Settings](docs/features/settings.md) — Follow the system or choose Light or Dark. Configure gestures, exclusions, shortcuts, double-click behavior, sorting, menu placement, history, storage and updates where available.
- [Quick Start](docs/features/onboarding.md) — Choose from 34 interface languages, including right-to-left layouts. Follow seven short lessons or explore the full 36-lesson catalog. Replay the animated guide, go back or skip optional OCR and permission steps. Reduced motion is respected where supported.

## Screenshots

The same two photos are selected in **Grid** and **List** on macOS. Below, Smart Redaction highlights two email addresses and a manually marked area in a PDF.

<p align="center">
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/en/dark/overview.webp"><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/en/light/overview.webp"><img src="docs/screenshots/en/light/overview.webp" width="410" alt="Two photos selected in the grid"></picture>
  <picture><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/en/dark/list.webp"><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/en/light/list.webp"><img src="docs/screenshots/en/light/list.webp" width="410" alt="The same files with sizes in list view"></picture>
</p>

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/en/dark/manual.webp"><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/en/light/manual.webp"><img src="docs/screenshots/en/light/manual.webp" width="1180" alt="Smart Redaction with a manual mask and two suggested email addresses on a PDF"></picture></p>

<details>
<summary>See the compact shelf, resize controls and Quick Start</summary>

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/en/dark/compact.webp"><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/en/light/compact.webp"><img src="docs/screenshots/en/light/compact.webp" width="306" alt="Compact shelf with a photograph"></picture></p>

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/en/dark/resize.webp"><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/en/light/resize.webp"><img src="docs/screenshots/en/light/resize.webp" width="516" alt="Resize controls for a batch of pictures"></picture></p>

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/en/dark/tour.webp"><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/en/light/tour.webp"><img src="docs/screenshots/en/light/tour.webp" width="724" alt="First Quick Start lesson"></picture></p>

</details>

## Everyday workflows

| Task | Steps |
| --- | --- |
| Send attachments | Gather files from different folders, check the count and drag them into a draft. |
| Prepare a web gallery | Select the photos, limit the long edge and [compare compressed copies](docs/features/images.md#compress-images). |
| File receipts | Put pictures in date order, choose Images to PDF and use Fit to retain the edges. |
| Search an old scan | Make a searchable PDF and check a known number on a rotated page. |
| Copy a printed note | Paste a photo, choose Extract Text and check the text before copying. |
| Share a photograph | Strip GPS and device details from a copy, then inspect its metadata. |
| Share a contract | Review every page, draw missed masks and reopen the exported PDF. |
| Meet an upload limit | Set the maximum size in kB, allow a lower resolution if suitable and play the result. |
| Protect a handoff | Create an encrypted archive, test extraction and send the password separately. |
| Repeat a monthly task | Save [a five-page workflow](docs/features/workflows.md#build-a-five-page-packet) and check the inputs on each run. |

## Supported formats

| Input | Available results |
| --- | --- |
| Still JPEG, PNG, WebP | JPEG, PNG, WebP, PDF, TXT or redacted PNG |
| PDF | Combined, optimized or searchable PDF, TXT, editable DOCX, Markdown or image-only redacted PDF |
| DOCX, XLSX | Markdown can use saved formula results, which may be outdated. Smart Redaction supports editable Word documents and static workbooks within its [format limits](docs/shared/smart-redaction.md). The redacted spreadsheet loses its formatting. |
| UTF-8 TXT, MD, Markdown | Redacted text in the corresponding format |
| MP4, M4V, MOV, WebM, MKV | MP4 (H.264 or HEVC), WebM (VP9 or AV1) or silent GIF with compatible streams |
| Local files and folders | ZIP or 7z |

[Compatibility by operation](docs/guides/supported-formats.md) covers metadata, audio tracks, encryption, runtime requirements and exceptions.

## Privacy and data

Processing runs locally. Optional OCR packs and update checks need a connection. Clipboard items and history can persist in the profile. Saved archive passwords use native credential storage. Back up files separately. Rename, Move, Replace, Trash and explicit write-back can change originals.

**Detection can miss sensitive content.** Check the exported copy before sharing. A redacted PDF loses searchable text and accessibility tags. See [data handling](docs/guides/privacy.md) and [backup and recovery](docs/shared/index.md).

## Desktop availability

| Development target | Internal distribution route |
| --- | --- |
| [macOS 14+ · Apple silicon](docs/macos/index.md) | DMG · Sparkle 2 |
| [Windows 10 build 19041+ · x64](docs/windows/index.md) | Inno Setup · WinSparkle |
| [Ubuntu 24.04 · amd64](docs/linux/index.md) | DEB · signed APT repository |

Use the sliders on an expanded shelf to pin or unpin it. Restore pinned and recent shelves from the menu bar on macOS or the compact shelf menu on Windows and Linux. The native menu bar, shake and modifier gestures, and global shortcuts described here are specific to macOS.

Clipboard and drag support differ across desktops. Wayland can restrict placement. Automated builds do not verify installed products. The [dependency review](docs/development/dependencies.md) covers the Linux D-Bus fix and four open maintenance notices.

## Download and installation

There is no public installer or live update service. The platform guides describe internal builds. For development, build from source. Before changing versions, [preserve your profile](docs/development/profile.md).

## Get started

1. Choose a language and appearance. Take the short tour or continue to setup.
2. On macOS choose **New Shelf** and add two sample photos.
3. Open **All Actions** and choose **Resize images** under the **Image Actions** heading. Enable **Make a copy**, choose **In a new shelf** and click **Apply**.
4. Drag the copies into a folder. [Follow the walkthrough](docs/guides/getting-started.md).

## Documentation

[All guides](docs/README.md) · [Keyboard shortcuts](docs/guides/keyboard-shortcuts.md) · [FAQ](docs/guides/faq.md) · [Troubleshooting](docs/guides/troubleshooting.md)

## Build from source

After installing the [platform prerequisites](docs/development/build.md), use a development account and sample files.

```sh
git clone --branch develop https://github.com/madebydaniz/readydrop.git
cd readydrop
node scripts/prepare-ocr.mjs
cargo run --locked
```

## Technology

Rust and GPUI provide the native interface. Document processing uses PDFium and local OCR with Tesseract. Video tools use FFmpeg and FFprobe. See [build checks and architecture](docs/development/build.md#checks).

## Contribute

Read the [contribution guide](CONTRIBUTING.md) for reproduction steps, checks and review conventions.

## Support ReadyDrop

Try a guide with sample files, report a reproducible problem or suggest a translation correction in [Issues](https://github.com/madebydaniz/readydrop/issues). Remove private data first.

## License and credits

[MIT](LICENSE) covers ReadyDrop. Thanks to the GPUI, Tesseract, PDFium, FFmpeg and Rust communities. Dependencies, helpers and language models have [their own notices](docs/development/build.md#notices).
