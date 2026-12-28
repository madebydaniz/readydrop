# What stays on the device

[ReadyDrop](../../README.md) · [Guides](../README.md)

ReadyDrop performs document, image, recognition, redaction, archive and video work locally. Installed OCR uses language models and a local runtime. FFmpeg and FFprobe run as helpers for video. This does not prevent the desktop, a cloud-synced destination or an app receiving your drop from transmitting files.

## Before collecting

- Restrict clipboard and file permissions to the intended task. Clipboard contents may also be available to clipboard managers. A collected link is stored without automatically retrieving the page. Opening links is a separate action.
- A shelf can remember names and paths to external files. Managed screenshots, text and links can persist in the profile. Pins, history, recent jobs and destination folders can reveal project information.
- Processing can create working files and persistent results. Keep free space available. Do not assume interrupted tasks or clearing history securely erase all working data.

## Before sharing

Keep **Make a copy** enabled where available. Move, Rename, Replace, Move to Trash and writing back can change or remove originals. Check the exact destination. Removing a reference alone leaves an external file in place.

[Metadata removal](../features/images.md#remove-image-metadata) targets supported fields. [Smart Redaction](../shared/smart-redaction.md) requires inspection even after a successful scan. Read every exported page and check names, links, numbers, hidden content and the filename separately. Passwords saved for [archives](../features/archives.md) use native credential storage. ZIP entry names can still disclose content.

## Connectivity and recovery

Optional OCR model downloads, update checks and update downloads need network access. Automatic update checks start disabled. Opening external links can also use the network. Building from source needs additional downloads. Installed processing does not need a remote conversion service.

Use **Settings → General → App data → Manage** to inspect storage. Read the affected categories before deleting anything. Quit before backing up the profile. Preserve originals and separately stored credentials. See [retention, updates and backup](../shared/index.md) and [profile recovery](../development/profile.md).
