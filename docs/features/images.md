# Prepare images for sharing

[ReadyDrop](../../README.md) · [Guides](../README.md)

Start with still JPEG, PNG or WebP files or a pasted image. Select the photographs you need, open **All Actions**, choose a tool under the **Image Actions** heading and check the accepted inputs. Choose where to [deliver the results](workflows.md). Keep **Make a copy** enabled for external files you want to preserve.

## Resize images

Choose a maximum width, height or long edge, in pixels (1–16,384). Use a 640, 1280 or 1920 preset or enter a value. The other dimension follows the aspect ratio. Leave enlargement off to avoid stretching a smaller image. For a mix of portrait and landscape shots, limit the long edge.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/resize.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/resize.webp"><img src="../screenshots/en/light/resize.webp" width="516" alt="Maximum long edge of 1280 pixels for a photo batch"></picture></p>

## Convert format

Choose JPEG for a photograph when some loss is acceptable. Set quality from 1 to 100. JPEG cannot retain transparency, so choose a white or black background. Use PNG or lossless WebP when preserving transparent edges matters. Check the recipient's support for WebP. Conversion and resizing can change embedded data.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/convert.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/convert.webp"><img src="../screenshots/en/light/convert.webp" width="516" alt="Conversion of a batch to lossless WebP"></picture></p>

## Compress images

Keep the format and compare the input, compression attempt, final size and space saved. JPEG quality controls a lossy encode. PNG compression effort trades time for size. WebP output uses lossless compression. An already optimized file can show **No size reduction**. Check the result before deleting any source. Compression attempts to retain supported metadata, including orientation. Unsafe metadata can prevent processing. Use the separate removal tool to deliberately strip fields.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/compress.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/compress.webp"><img src="../screenshots/en/light/compress.webp" width="516" alt="JPEG quality and copy controls for compression"></picture></p>

<details>
<summary>Watch one batch from selection to delivery</summary>

<p align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="../screenshots/en/dark/compress.webp">
    <source media="(prefers-reduced-motion: reduce)" srcset="../screenshots/en/light/compress.webp">
    <source media="(prefers-color-scheme: dark)" srcset="../animations/image-batch-dark.webp">
    <source media="(prefers-color-scheme: light)" srcset="../animations/image-batch-light.webp">
    <img src="../screenshots/en/light/compress.webp" width="520" alt="Two photos selected on a mixed shelf, compression settings, file sizes and the updated shelf">
  </picture>
</p>

The two photos are selected again on return. The PDF and video stay on the shelf. [Replay in light](../animations/image-batch-light.webp) or [dark](../animations/image-batch-dark.webp).

</details>

## Remove image metadata

1. Check **Location and GPS**, date and time, device identifiers, and author or personal details. These are the default groups.
2. Decide whether to remove descriptions, keywords, software and copyright. Leave a group unchecked to request preservation of supported values. GPS timestamps also relate to time. A value shared by two groups can be removed with either.
3. Apply to a copy. Inspect the exported image's orientation, color and metadata with another viewer.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/metadata.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/metadata.webp"><img src="../screenshots/en/light/metadata.webp" width="516" alt="Four selected metadata groups and four optional groups"></picture></p>

Recognized containers include JPEG EXIF, XMP, IPTC and comments, PNG EXIF, text and time chunks, and WebP EXIF and XMP. Unknown fields or unsafe layouts can prevent selective removal. This is not a forensic scrub. File names, filesystem dates and visible text can still reveal information. For content in the picture itself see [Smart Redaction](../shared/smart-redaction.md).
