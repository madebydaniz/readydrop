# Troubleshooting

[ReadyDrop](../../README.md) · [Guides](../README.md)

Start with a small copy in a writable local folder. Note the build under **About**, the operating system, the action and the exact message. Keep successful outputs separate from attempts.

| Symptom | Check first | Safe next step |
| --- | --- | --- |
| A gesture or drop has no effect | Activation preferences, ignored apps, permissions, desktop session and receiving app | Use a visible shelf and a single local file. Try Copy rather than moving the original. |
| An item is missing | Was the original moved? Is a network drive offline? | Reconnect the volume or add the current file. A history reference cannot recover bytes. |
| An action is absent | Selection, menu placement, actual format, installed runtime | Clear the selection and test a known [supported input](supported-formats.md). |
| An image or PDF is no smaller | Input already optimized or metadata cannot be safely carried over | Inspect the reported attempt. Avoid repeated lossy conversion merely to shave off bytes. |
| OCR misses a page | Model installation, scan quality, crop and text layer | Check [languages](../features/ocr.md). For Markdown test Always run OCR on a copy. Inspect digits manually. |
| Redaction cannot proceed | Overlapping masks, incomplete scans or pending confirmations | Resolve the conflict, check the unchanged pages and re-confirm edited files. Never distribute an unverified partial result. |
| Video processing is unavailable | Both helper binaries, codecs and color information | Check [runtime setup](../development/build.md) and try a compatible short clip. |
| A [Word copy](../features/pdf.md#edit-a-pdf-in-word) looks different | Reflow, recognition languages or conflicting text layers | Compare the PDF and DOCX side by side. Check page order and numbers, then retry with the right languages or obtain a readable original. |
| An archive will not open | Extractor compatibility, password and encryption mode | Test with a compatible reader in a new folder. Do not overwrite the inputs. |
| An output failed | Free space, permissions, name conflicts and stale inputs | Inspect completed files, fix the cause and retry within the run. |
| Settings will not load | Profile schema, concurrent sessions and backups | Quit, preserve the profile and follow [recovery](../development/profile.md). |

For update failures keep the existing version and respect signature or trust errors. See [updates](../shared/index.md). If reporting an issue, share a synthetic example with [reproduction steps](../../CONTRIBUTING.md).
