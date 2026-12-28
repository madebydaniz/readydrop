# Read text in pictures and scans

[ReadyDrop](../../README.md) · [Guides](../README.md)

Open **All Actions** and choose **Extract Text** under the **Text Actions** heading. This creates UTF-8 text that can be copied into an editor. To keep the page layout and add search, choose [Make PDF Searchable](pdf.md#make-pdf-searchable).

1. Add photographs of notes, screenshots or PDFs. Select the files to process. Check the input count.
2. Choose the languages used in the material. The runtime can use several together. Start with the smallest set that covers the document. Explicit choices take precedence over shelf and app defaults.
3. Choose the result destination and apply. PDF extraction can use an existing text layer and recognize scanned material locally. Review page failures before relying on a batch.
4. Open the text output or copy the recognized text. Compare columns, dates, names and identifiers with the original.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/extract.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/extract.webp"><img src="../screenshots/en/light/extract.webp" width="516" alt="German selected for text extraction with two more installed languages available"></picture></p>

## Manage models

Use **Manage** or **Settings → OCR & Languages**. The prepared runtime includes English, German and Persian. The catalog also offers French, Spanish, Italian, Dutch, Portuguese, Turkish, Arabic, Russian, Ukrainian, Polish, Swedish, Japanese, Simplified Chinese and Korean. Install missing packs while connected. The manager checks downloaded data. Choose defaults from the installed languages. Remove unused optional packs after checking saved workflows. Bundled models stay available.

Recognition runs offline once the local runtime and required models are present. The interface language is independent. A blurry scan, skew, a damaged text layer or small print can reduce accuracy. **Persian OCR is experimental**, especially mixed scripts, half-spaces, digit shapes and ordering. Never use successful extraction as proof that personal details were found. See [recognition troubleshooting](../guides/troubleshooting.md).
