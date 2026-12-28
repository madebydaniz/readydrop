# Convert documents to Markdown

[ReadyDrop](../../README.md) · [Guides](../README.md) · [Updates and app data](index.md) · [Platform guides](../README.md#platform-guides)

Drop a PDF, DOCX or XLSX onto a shelf. Open **All Actions** and choose **Convert to Markdown** under the **Documents** heading. Select specific items first to limit the conversion. ReadyDrop writes one UTF-8 `.md` file per document and keeps the originals on disk. A name conflict keeps both files.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/markdown-mixed.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/markdown-mixed.webp"><img src="../screenshots/en/light/markdown-mixed.webp" width="516" alt="Convert four documents to Markdown with automatic PDF recognition and visible Excel sheets"></picture></p>

1. Review the selection. Only PDF inputs show **PDF OCR** and only Excel workbooks show **Excel sheets**.
2. Open **More options** to choose recognition languages or individual sheets by name. Keep at least one sheet selected in each workbook.
3. Choose **In this shelf**, **In a new shelf** or your file manager. Only the file manager asks for **Save in**. Click **Apply**.
4. Check each result for warnings. Use **Preview** to read the Markdown source or **Copy Markdown** to paste the text into an editor. The preview does not load external content. You can also drag the selected files from the destination shelf.

If one document fails, the other results remain available. **Retry** keeps the settings used for that run and skips successful outputs. In **Workflows**, you can choose a previous step’s PDF as input, for example after **Images to PDF**.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/markdown.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/markdown.webp"><img src="../screenshots/en/light/markdown.webp" width="516" alt="PDF-only conversion with automatic OCR and output on the same shelf"></picture></p>

## Defaults

Set the following options in **Settings → Documents**. Changes apply to new conversions and open fields that still use their defaults. Explicit choices and jobs already running keep their settings.

- **PDF OCR** defaults to **Auto**. It uses existing text and checks pages that may need recognition. **Off** uses only embedded text and can miss scans. **Always run OCR** reads the rendered page, which can introduce recognition errors even on digital documents.
- **Excel sheets** defaults to **Visible sheets**. Choose **All sheets** to include hidden worksheets. Check for private information before sharing. Selected sheets appear in workbook order in a single file.

Install the languages you need in **Settings → OCR & Languages** before working offline. Conversion runs locally. No Office installation or online conversion service is required. Manage storage in **Settings → General → App data → Manage**.

## Examples

In the [Word example](../../tests/markdown/Notes.docx), a heading, formatted text and a nested list become the following Markdown excerpts.

```markdown
# Project notes

**Bold** and *italic* \[draft\] \* 2

فارسی می‌روم ReadyDrop 2026 ۱۲۳

- First
    - Nested
- Last
```

In the [workbook example](../../tests/markdown/Budget.xlsx), the first row contains data. An empty table heading keeps that row in the body and preserves its blank third cell.

```markdown
## Orders

|  |  |  |  |  |
| --- | --- | --- | --- | --- |
| 00042 | 0007 |  | 2024-02-29 | 12.5% |
| 7 | Formula (no cached result): =SUM(A2,1) | A\|B | [Sales](<https://example.org/sales>) |  |
```

See the complete [Word output](../../tests/markdown/expected/Notes.md) and [Excel output](../../tests/markdown/expected/Budget.md).

## What to check

- **PDF** supports digital, scanned and mixed pages. Verify reading order, columns, page rotation and simple ruled tables. Complex layouts, heading levels and link targets may be lost. Check recognition against the page, especially numbers, spacing and mixed Persian and English. Mixed Persian OCR is experimental.
- **DOCX** supports common headings, paragraphs, bold, italics, lists, links and simple tables. Comments and hidden text are excluded. Advanced styles, merged cells and floating objects can lose structure.
- **XLSX** uses saved formula results, which may be stale. It never recalculates a formula. Missing results are shown as labeled formula text. Some custom formats fall back to raw values. Large or sparse tables can exceed the processing limits. If a workbook exceeds a limit, split it or choose fewer sheets.
- Images, charts and equations are outside the text export. Review omission warnings before relying on a result. Password-protected and damaged documents may need an unlocked, readable copy. Save legacy DOC or XLS files as DOCX or XLSX first.
