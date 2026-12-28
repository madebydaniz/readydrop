# Format compatibility

[ReadyDrop](../../README.md) · [Guides](../README.md)

Eligibility depends on the action, the actual content, the local runtime and the destination. A file that can be collected may be unsuitable for conversion. Work on a copy first.

| Operation | Reads | Writes | Important limit |
| --- | --- | --- | --- |
| [Collect](../features/clipboard.md) | Local files and folders, text, HTTP(S), image data | References or managed items | External app and OS decide clipboard and drag formats. |
| [Image tools](../features/images.md) | Still JPEG, PNG, WebP | Same format for resize or compression, or convert to JPEG, PNG, WebP | JPEG flattens transparency. Animated input is outside this path. |
| Image metadata | Supported EXIF, XMP, IPTC and container fields in the three still formats | Selected groups removed in their container | Fields vary by format. No general tag editor. |
| [PDF creation and assembly](../features/pdf.md) | Still images, PDFs, or an ordered mix | One PDF per assembly | Not an Office conversion. |
| PDF optimization or search | Writable PDF per input | PDF with recompressed streams or an invisible text layer | Restrictions include encryption and forms. A signed original must be retained. |
| [PDF to Word](../features/pdf.md#edit-a-pdf-in-word) | Readable PDF, including scans | One editable DOCX per PDF | Local OCR for scans. Check reconstructed layout, digits and reading order. |
| [Extract Text](../features/ocr.md) | PDF and still images | UTF-8 TXT | Native text or local OCR with installed models. |
| [Convert to Markdown](../shared/markdown.md) | PDF, DOCX, XLSX | UTF-8 MD | Choose Excel sheets. Saved formula results may be stale. ReadyDrop does not recalculate formulas or reproduce the original layout. |
| [Smart Redaction](../shared/smart-redaction.md) | JPEG, PNG, WebP | Fresh PNG | Review pixel masks. |
| Smart Redaction | PDF | Image-only PDF | Search, selectable text and accessibility structure are lost. |
| Smart Redaction | UTF-8 TXT, MD or Markdown | Corresponding text copy | Inspect source syntax and links. |
| Smart Redaction | Supported text DOCX or static XLSX | Editable DOCX or rebuilt XLSX respectively | Unsupported document parts or formulas can block export. Spreadsheet formatting is lost. |
| [Video](../features/video.md) | Compatible MP4, M4V, MOV, MKV, WebM | Conversion targets MP4 (H.264, HEVC), WebM (VP9, AV1), or GIF via its own tool | FFmpeg and FFprobe required. Reading a container does not imply it is a conversion target. |
| Video tags and audio | Supported MP4/MOV for tags, compatible tracks for mute | Copy with checked tags removed or audio removed | Other tags can survive. Speed changes have extra-track restrictions. GIF has no audio. |
| [Create Archive](../features/archives.md) | Selected files and folders | ZIP or 7z, optional AES-256 | Only 7z offers encrypted names here. Use a compatible extractor. |

Legacy DOC and XLS, general archive extraction and arbitrary video stream editing are outside these documented actions. On macOS, Windows and Linux check local codec availability, credential services and [platform constraints](../README.md#platform-guides) before relying on automation.
