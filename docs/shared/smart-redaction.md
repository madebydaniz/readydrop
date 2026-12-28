# Smart Redaction

[ReadyDrop](../../README.md) · [Guides](../README.md)

Use **All Actions → Smart Redaction** to review text-based Word documents (`.docx`), static Excel workbooks (`.xlsx`), PDFs, static JPEG, PNG or WebP images and UTF-8 plain text (`.txt`) or Markdown files (`.md`, `.markdown`). Select specific items first to limit the batch. With no explicit selection the action uses eligible shelf items. After **Deselect all**, choose at least one item to continue.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/redaction-markdown.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/redaction-markdown.webp"><img src="../screenshots/en/light/redaction-markdown.webp" width="1180" alt="Markdown source and its matching findings in Smart Redaction"></picture></p>

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/redact.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/redact.webp"><img src="../screenshots/en/light/redact.webp" width="516" alt="On-device scanning with categories and a choice of plain text or regex"></picture></p>

## Review a copy

1. Choose categories and optionally enter plain text or a regular expression. Set **Show result** to this shelf, a new shelf or the file manager. Only the file manager needs a folder.
2. Choose **Scan**. The app scans locally and never tests credentials against a service. Recognition on images and scanned PDF pages uses the installed languages from **OCR & Languages**. To mark images or PDF pages by hand without running OCR, clear all categories and leave the phrase empty.
3. Resize the review window to inspect the active file. On a narrow window switch between **Findings** and **Preview**. Choose a row to locate a match in **Original**. Hover over the value for the DOCX location, the Markdown line and column or the box coordinates in oriented image pixels. Use the checkbox to change only that occurrence. **Select all** and **Deselect all** affect the current PDF page or the current image, DOCX, workbook, text or Markdown file. Enter a phrase or pattern and choose **Add matches** to add case-sensitive occurrences to that scope. Existing findings stay visible and keep their decisions. Use **Tab** to move focus and **F6** to switch between editing and actions.
4. Switch to **Redacted preview** to check the current decisions. Scroll and use the page controls for long Markdown, including links, comments, code and front matter. On images **Fit** uses the available space. **100%** shows one source pixel per logical point. Scroll at higher magnification. In **Original**, drag on empty space to draw a box. Open the info button below the preview for editing tips. Select any manual or OCR box, drag inside it to move it, or drag one of its four handles to resize it. Use **Delete** on the active row or press **Delete** or **Backspace** to remove that box. For a multiword OCR match, the checkbox controls the whole finding. Editing one box leaves its neighbors in place. Check the entire value again in **Redacted preview**.
5. Choose **Confirm file** for each image, DOCX, workbook, text or Markdown file and **Confirm page** for each PDF page, including pages without suggestions. A file with nothing selected produces no copy. Changing a decision requires a fresh confirmation. Check the batch totals before choosing **Create redacted copies**. The number on the button counts output files. The footer explains what still needs attention. **Close** leaves the review without creating more copies.
6. Reopen each saved copy and inspect it before sharing. A successful export confirms file creation. Recognition can miss content or select the wrong words, including when there are no matches. Check filenames and linked files too.

A copy uses the original stem followed by ` - Redacted` and a collision-safe suffix if needed. Current Shelf replaces the matching shelf reference. The original stays on disk. After a cancelled scan, review completed pages and files and use **Scan remaining files** to continue. **Rescan this file** applies only to the affected input. Cancellation retains already published copies. Retry skips those copies and uses the original settings snapshot. A changed input requires a new scan and review. For a replaced file with a different identity, add the replacement again.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/manual.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/manual.webp"><img src="../screenshots/en/light/manual.webp" width="1180" alt="A manual rectangle alongside two suggested email addresses on the original PDF"></picture></p>

### Check the mask boundaries

Zoom in before confirming. A match for part of a number can cover a whole recognized word. Inspect both ends of the number. If accepted and rejected regions overlap, make their decisions consistent or clear them and draw the required mask. Check whether a manual mask also hides text you intended to leave visible.

On a page without masks, inspect the entire page before choosing **Leave page unchanged**. That page remains visible in the exported PDF. **Skip image** produces no copy of an unmasked standalone image.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/review.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/review.webp"><img src="../screenshots/en/light/review.webp" width="1180" alt="Redacted preview of the same travel brief with the two suggested email addresses masked"></picture></p>

## Search the original

Choose Plain text (the default) for literal characters such as `.+(`, or Regex for patterns. Scan applies the optional query separately to each input and page. **Add matches** always searches the active original file, PDF page or recognized image text, even while viewing the redacted copy. Changing modes and pasting never run a search. **Use selection as phrase** returns to Plain text.

The [Rust regex 1.13.2 syntax](https://docs.rs/regex/1.13.2/regex/#syntax) supports Unicode classes, alternation, repetition, groups and inline flags such as `(?i)`. Lookaround and backreferences are unsupported. Try `[\w.+-]+@example\.org\b` or `CASE-(\d{4})`. Each nonempty, nonoverlapping full match becomes one candidate, including the prefix outside the capture group. Anchors `^` and `$` refer to the search unit. This is the entire text for Markdown and TXT, one page for PDF and the OCR text for an image. In Word each unit may span runs but stops at a paragraph, cell, document part, tab or break. Use `(?m)` for line anchors. Image and PDF matches cover whole mapped words.

Regex keeps the pattern available after a search. Counts distinguish matches, additions and exact source ranges already listed. Only new findings require reconfirmation. Repeating a search keeps unchecked decisions intact. An error, cancellation or limit failure adds nothing.

Per search, allow up to 1,024 UTF-8 bytes of pattern, nesting depth 64, 1 MiB compiled size and a 1 MiB DFA cache limit. A unit group (file, page or image) allows 2 MiB of text, 65,536 word boxes and 2,048 total findings. Regex checks at most 8,192 matches including empty ones, charging each remaining suffix searched against a 128 MiB budget.

## Select text in Markdown, TXT, DOCX and XLSX

In **Original**, every match has a yellow background as soon as the scan finishes. Unchecked matches are paler and the active match is darker. A text selection appears in blue.

Drag over document text. Right-click the selection, Control-click on macOS, or press **Shift+F10** with the preview focused. Use the arrow keys and Enter to choose an action. Escape closes the menu.

- **Copy** copies the selected text in the current view. In **Redacted preview**, only the displayed text is available. Section labels and line numbers stay out of the selection.
- **Mark selection** affects this occurrence only. The button below the preview does the same thing. Marking a rejected finding selects it again. Marking an accepted finding reveals it and keeps your confirmation.
- **Use selection as phrase** fills and focuses the single-line phrase field without changing the clipboard. Choose **Add matches** to search the current file. Repeating a search keeps rejected matches unchecked.

Use Command on macOS or Ctrl on Windows and Linux with A or C in the focused preview or field. Cut and paste work in editable fields. Pasting does not start a search. Select a single line for the phrase field. To review a changed source, scan it again.

## Review an editable spreadsheet

Use a simple `.xlsx` workbook containing static cells. Each cell is a separate search unit, including for `^` and `$`. The preview identifies the worksheet and cell address. Mark text within a cell. Repeated values in different cells have independent decisions, even when they share an entry in the source string table. Confirm the whole workbook once.

- Search uses stored strings (including rich text runs), numbers and boolean values (`0` or `1`). Sheets, rows and columns explicitly flagged as hidden are included and labeled. Very hidden sheets are included too. Check the original file and sheet names separately. Names stay unchanged and are outside the search scope.
- The copy is a fresh workbook of values. Selected cells become literal strings with markers at the chosen ranges. Unchanged numbers and booleans retain their types. The writer preserves cell addresses, sheet order and hidden flags, then rereads the staged file and checks the cell values and layout before publishing. It omits unused strings, document properties and formatting. Formatted dates may appear as serial numbers.
- Formulas (including cached values), error cells, comments, macros, links, embedded objects, encrypted packages, merged ranges, defined names, explicit date types and unsupported extensions can prevent export. Use a simple static copy. XML text with Excel escape sequences is unsupported. Files are limited to 32 MiB compressed, 48 MiB expanded, 12 MiB per part, 512 entries, 128 worksheets, 32,768 nonempty cells or shared strings and 2 MiB of searchable text.

## Review an editable Word document

**Document text** shows paragraphs, headings, lists, table cells (including nested tables), headers, footers, footnotes and endnotes. Hidden text is included. Each label identifies the part and paragraph, with table, row and cell numbers where applicable. A header or footer shared by several sections is shown once. Editing it changes all its uses.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/redaction-docx.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/redaction-docx.webp"><img src="../screenshots/en/light/redaction-docx.webp" width="1180" alt="Text from a Word document with individual matches and their locations"></picture></p>

- **Add matches** searches the entire current document, including its headers and notes. Text can span different runs within a paragraph. A match cannot cross a paragraph, cell, story, tab or line break. For a single occurrence, drag across text in **Original** and choose **Mark selection**.
- In Plain text mode a new match clears the input, reveals the finding and reopens the file for review. A duplicate clears the input and preserves your previous decision. If no match is found, the phrase stays available to edit.
- Long previews use **Section** for navigation. These are display chunks. Word can lay out the document differently. Inspect each occurrence and choose **Confirm file** once for the whole document.
- The new editable DOCX replaces selected characters across their original text runs. Overlapping ranges receive one marker. The original stays on disk. Tables, paragraph structure, section order and formatting of remaining text are retained. The change in text length can shift Word page breaks.

### What changes in the copy

ReadyDrop removes recognized document properties (including author, last editor and custom properties), old thumbnails, comments and their anchors. Body text beside comments remains. External hyperlinks become plain text with their destination and tooltip removed. No link is followed. Unselected text, including hidden text, remains. Review the copy and its filename before sharing. Other identifying information, such as bookmark and style names, can remain.

### Supported files and limits

The local reader accepts UTF-8 OOXML WordprocessingML in the Transitional and Strict main namespaces and their Office relationship namespaces. Common styles, numbering, fonts, themes and structural markup such as Word paragraph IDs and math settings can accompany the text. ReadyDrop needs no Word installation, network service or OCR model for DOCX.

A file is blocked if it contains images in the document, drawings, text boxes, charts, SmartArt, embedded or linked objects, imported content, tracked changes, fields, content controls, custom XML, unsupported comments or unknown content. Encrypted, signed, macro-enabled and malformed packages are blocked. A removable document thumbnail alone is allowed. Unusual part names, unsupported namespace extensions or nonstandard relationships can also prevent processing.

Limits per document include 32 MiB for the ZIP, 48 MiB expanded, 12 MiB per part, 512 entries, XML depth 64, 400,000 XML nodes across retained parts, 32,768 paragraphs, 2 MiB of indexed text and 2,048 findings. A file over a limit cannot produce a partial copy. A changed input requires a new review. ReadyDrop checks the rebuilt package, references and redacted text before publishing.

## Review a multipage PDF

Choose a PDF directly from the shelf. Use the **File** arrows in the header to change inputs. The **Page** arrows above the preview move within the active PDF. You can start checking the first page while later pages are scanning. If the preview arrives first, wait for the findings pane before editing. A waiting page has no review result yet. Moving between pages keeps the zoom, scroll position, selection and confirmation for each page.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/redaction-pages.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/redaction-pages.webp"><img src="../screenshots/en/light/redaction-pages.webp" width="1180" alt="Review of the first page of a three-page PDF with file and page navigation"></picture></p>

ReadyDrop uses text with reliable word positions on text pages. Scans, mixed image and text pages and unreliable character maps use local OCR of the visible page. Install the relevant languages before scanning. Check handwriting, vertical text, mixed scripts and text near page boundaries manually. A page with no suggestions can still contain private information.

**Create redacted copies** makes one new image-only PDF per reviewed PDF with at least one selected region. Check **Files ready** for the output count. Every page is rendered at 180 dpi, including unchanged pages. Rotation and the visible crop are baked into the image. Coordinates start at the top left of that image. Selected regions become opaque black pixels. Compare **Redacted preview** and the saved document at high zoom. Fine print, colors and vector edges can differ from the original.

The new document loses searchable text, interactive links, editing structure and accessibility tags. It contains only the visible page images. Original objects, attachments, scripts, metadata and hidden notes are discarded. Text visible outside the selected regions can still be read or recognized by OCR. A failed document produces no partial PDF. Resume a cancelled scan to process just the remaining pages. Cancelling an export keeps previously completed files. Retry rebuilds the unfinished PDF in full.

Encrypted, malformed, signed and interactive form PDFs cannot be processed. Visible annotations are rejected, except plain links with no border or appearance. Hidden and NoView annotations are omitted. Nonstandard page units are unsupported. Limits include 1,000 pages, 128 MiB per input or output, 12 million pixels per rendered page and 8,192 pixels per edge. Oversize documents fail without lowering export resolution. Fit previews can use a smaller thumbnail. Zoom loads full resolution for the active page.

## What the scan looks for

| Category | Scope and limitations |
| --- | --- |
| Email | Common ASCII addresses with a dotted domain. Internationalized or quoted addresses may be missed. |
| Phone | 8–15 digits with common formatting, country or trunk prefixes, or ten digits. Numeric identifiers can match. No directory lookup. |
| Cards | 13–19 digits, optional spaces or hyphens, Luhn checksum. Other identifiers can satisfy the checksum. |
| IBAN | Two letters, two check digits and a 15–34 character account identifier in total, optional spaces, mod 97. No country registry or account verification. |
| IP | IPv4 and IPv6 literals verified by the address parser. A port, subnet or zone suffix can affect recognition. |
| Keys and access tokens | Selected GitHub, AWS, Stripe, sk-, Slack, JWT-like and Bearer patterns. Unrecognized formats and short values can be missed. |
| Passwords | Assigned values after password, passwd, Passwort or the Persian password label, with a colon or equals sign. Complex escaping or multiline secrets need manual review. |
| Exact phrase | Literal, non-overlapping occurrences in source or recognized words. Includes Persian half-spaces. Spelling, digit forms and spacing must match. |

The category scan maps Persian and Arabic-Indic digits back to the original source offsets. OCR can change spacing, spelling or word order. Mixed Persian text remains experimental. There is no automatic name, postal address, face, signature or barcode detector. Unattended workflows and folder rules cannot apply redactions.

## Output and defaults

**Settings → Privacy & Redaction** controls the default categories and the shared **Text replacement** marker for TXT, Markdown, DOCX and XLSX. Existing Markdown marker preferences carry over. Changes apply to the next scan. Explicit category choices take priority. Review is required. Model storage stays in **OCR & Languages** and app storage in **General**.

- Images use the oriented source pixel grid. OCR matches cover entire intersecting words with a two-pixel margin. Manual boxes use the displayed coordinates mapped back to source pixels. The output is a fresh 8-bit RGBA PNG with opaque black selected pixels. EXIF, thumbnails, text chunks and ICC profiles are omitted. Color-managed images may look different because no profile conversion is performed. Transparent pixels outside marked regions can still contain RGB data. Animated and unsupported color formats are rejected.
- Markdown uses the source, including headings, tables, code, comments, links and front matter. The default marker is `[REDACTED]`. It may be escaped in labels, encoded in link destinations or quoted in front matter. A plain YAML scalar containing a replacement is quoted as a unit when needed, including inside flow lists. Check complex multiline scalars, tags and anchors manually. Overlapping accepted spans are replaced once. Source outside those spans stays unchanged. Complex nested syntax, malformed input or a selection containing structural delimiters can require manual correction. Check the source and rendered result. Referenced assets are left untouched. No links or images are fetched.
- Review limits include 2 MiB per Markdown source, 2,048 suggestions per image, Markdown file or PDF page and a shared 96 MiB preview and text budget. Split large batches when needed. The image decoder limits inputs to 24 megapixels and 16,384 pixels per side.
