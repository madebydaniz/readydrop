# Prepare a video

[ReadyDrop](../../README.md) · [Guides](../README.md)

Add a supported MP4, M4V, MOV, WebM or MKV and open a video action under **All Actions**. Local FFprobe inspects the streams and FFmpeg performs the work. Available codecs and acceleration depend on the runtime. Check the selected files before applying to a batch.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/video.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/video.webp"><img src="../screenshots/en/light/video.webp" width="516" alt="Video compression with quality, encoding preset and hardware controls"></picture></p>

## Choose an operation

| Action | Decision and result |
| --- | --- |
| Convert video | Choose MP4 with H.264 or HEVC, or WebM with VP9 or AV1. Match the player to both codec and container. |
| Compress video | Set quality, encoding effort (Fast, Balanced or Smaller file) and optional hardware encoding. A result that saves no space may produce no file. |
| Fit to target size | Enter a maximum in kB. Allow lower resolution if acceptable. Attempts can fail when the limit is too small. |
| Resize video | Limit dimensions or choose a percentage. Enable enlargement only if needed. |
| Crop video | Set the frame by pixels or aspect ratio such as 16:9, 9:16 or 1:1. Drag on the frame to place it. |
| Remove video metadata | For compatible MP4 and MOV, check supported container and stream tags. Unsafe removal can block saving. Other identifying information may remain. |
| Watermark | Enter text or choose a logo. Set position, size, opacity, rotation and margin. Check the font and color for text. Refresh the preview. |
| Change speed | Choose 25–400%. Keep or adjust frame rate. Audio follows the change. Chapters and extra tracks are unsupported here. |
| Remove audio | Drop all audio tracks while copying the video without re-encoding. An input without audio needs no such pass. |
| Video to GIF | Choose 1–50 frames per second and looping. The result contains no audio, subtitles or other tracks. |
| HDR to SDR | Explicitly map supported BT.2020 PQ or HLG material to BT.709 SDR. HLG assumes 1000 nits. Inspect highlights and skin tones. |

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/watermark.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/watermark.webp"><img src="../screenshots/en/light/watermark.webp" width="516" alt="Watermark text and a frame preview with the mark in the bottom right corner"></picture></p>

## Check the result

Choose a shelf or file destination. Follow progress, cancel if necessary and inspect successful copies before retrying failed items. Open **Before / after** to compare frames, resolution, codec, duration and size. Play the entire result with audio in the target player. A sample frame cannot establish synchronization or hardware color fidelity.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/comparison.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/comparison.webp"><img src="../screenshots/en/light/comparison.webp" width="516" alt="Source and compressed video frames with file information"></picture></p>

For a recurring upload, save a video workflow with a resize, watermark and compression step. Keep intermediate files only when needed. See [video automation](automation.md) for unattended runs. Mixed streams, unknown color characteristics or unavailable encoders can limit actions.
