# Assemble, search and convert PDFs

[ReadyDrop](../../README.md) · [Guides](../README.md)

Select your files and open **All Actions**. Choose a tool under the **PDF Actions** heading. Check the input order in the tool. A shelf's display order can differ from the reading order you want.

## Make one document

- **Images to PDF** makes one page per still JPEG, PNG or WebP. Reorder the pictures first. Use Auto, A4 or Letter, set margins from 0 to 250 pt where available, and choose Fit to keep the whole picture or Crop to fill to trim the edges. Check receipt totals near the edge.
- **Merge PDFs** joins documents in the chosen order. Each PDF retains its internal page order.
- **Combine images and PDFs** interleaves picture pages with existing documents. Put a cover image before the first PDF, for example.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/create.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/create.webp"><img src="../screenshots/en/light/create.webp" width="516" alt="Four photographs in Images to PDF with page size set to Auto"></picture></p>

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/merge.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/merge.webp"><img src="../screenshots/en/light/merge.webp" width="516" alt="Merge two PDFs after checking their order"></picture></p>

## Reduce file size

**Optimize PDFs** recompresses streams without rasterizing pages. Keep **Make a copy** on. Compare original and final sizes. If the attempt is no smaller, the original bytes are retained. This lossless operation cannot promise a particular size reduction.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/optimize.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/optimize.webp"><img src="../screenshots/en/light/optimize.webp" width="516" alt="Lossless PDF optimization with Make a copy enabled"></picture></p>

## Make PDF Searchable

Choose the recognition languages for the scanned material. Apply to create a new PDF for each input. Usable existing text is retained. The app adds an invisible text layer where recognition is required and avoids inventing text on blank pages. Page artwork stays in place. Check rotated and cropped pages, search a phrase and copy a number to a text editor. OCR can miss words or get reading order wrong even when the page looks right.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/searchable.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/searchable.webp"><img src="../screenshots/en/light/searchable.webp" width="516" alt="Recognition languages for a searchable copy of two PDFs"></picture></p>

Encrypted documents and interactive forms can block writing. Keep the original of a signed PDF. Rewriting can invalidate signatures. Searchable text is recoverable. To remove content, [review a redacted copy](../shared/smart-redaction.md) instead. For plain text, use [OCR](ocr.md). For an editable outline see [Markdown](../shared/markdown.md).

## Edit a PDF in Word

1. Select the PDFs you want to edit. Choose **All Actions → PDF Actions → PDF to Word**.
2. Choose the [installed languages](ocr.md) used in the scans. ReadyDrop reads usable PDF text and runs local OCR where needed.
3. Pick the current shelf, a new shelf or a folder and apply. Each successful input produces a separate, editable DOCX. The source PDF stays intact.

Open the copy in a word processor. Try changing a heading and a table cell. ReadyDrop reconstructs paragraphs, simple lists, tables and some illustrations. Page breaks follow the source, but fonts and reflow can change pagination. Check column order, table boundaries, images, mixed scripts, accents and numbers. Persian recognition remains experimental. For example, a scanned digit can be misread even when the paragraph direction is correct.

A locked input, unreadable page or conflicting text layers can prevent conversion. Check the original and the recognition languages before retrying. Keep the original for signatures, forms and exact appearance. To reuse the text, [pass the DOCX to Markdown](workflows.md#reuse-the-editable-copy).
