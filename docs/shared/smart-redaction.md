# Smart Redaction

Use **All Actions → Smart Redaction** to review static JPEG, PNG or WebP images and UTF-8 Markdown files (`.md`, `.markdown`). Select specific items first to limit the batch. With no explicit selection the action uses eligible shelf items. After **Deselect all**, choose at least one item to continue.

![Review on macOS with one occurrence highlighted in Markdown and seven suggestions beside the source](images/smart-redaction.png)

## Review a copy

1. Choose categories and optionally enter an exact phrase. Set **Show result** to this shelf, a new shelf or the file manager. Only the file manager needs a folder.
2. Choose **Scan**. The app scans locally and never tests credentials against a service. Image recognition uses the installed languages from **OCR & Languages**. To mark images by hand without running OCR, clear all categories and leave the phrase empty.
3. Resize the review window to inspect the active file. On a narrow window switch between **Findings** and **Preview**. Choose a row to locate a match in **Before**. Markdown locations show line and column. Image locations use oriented source pixels. Use the checkbox to change only that occurrence. **Select all** and **Deselect all** affect this file. **Find all** adds literal, case-sensitive matches to this file without resetting earlier decisions. Use **Tab** to move focus and **F6** to switch between editing and actions.
4. Switch to **After** to check the current decisions. Scroll and use the page controls for long Markdown, including links, comments, code and front matter. On images **Fit** uses the available space. **100%** shows one source pixel per logical point. Scroll at higher magnification. In **Before**, drag on empty space to draw a box. Select any manual or OCR box, drag inside it to move it, or drag one of its four handles to resize it. Use **Delete** on the active row or press **Delete** or **Backspace** to remove that box. For a multiword OCR match, the checkbox controls the whole finding. Editing one box leaves its neighbors in place. Check the entire value again in **After**.
5. Choose **Confirm & next** for each file. A file with nothing selected produces no copy. Changing a decision requires a fresh confirmation. Check the batch totals before choosing **Apply to batch**. This creates copies for all confirmed files with selections.
6. Reopen each saved copy and inspect it before sharing. A successful export confirms file creation. Recognition can miss content or select the wrong words, including when there are no matches. Check filenames and linked files too.

A copy uses the original stem followed by ` - Redacted` and a collision-safe suffix if needed. Current Shelf replaces the matching shelf reference. The original stays on disk. After a cancelled scan, review completed files and use **Scan remaining files** to continue. **Rescan this file** applies only to the affected input. Cancellation retains already published copies. Retry skips those copies and uses the original settings snapshot. A changed input requires a new scan and review. For a replaced file with a different identity, add the replacement again.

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

The category scan maps Persian and Arabic-Indic digits back to the original source offsets. OCR can change spacing, spelling or word order. Mixed Persian text remains experimental. There is no automatic name, postal address, face, signature or barcode detector. PDF and DOCX are outside this action. Unattended workflows and folder rules cannot apply redactions.

## Output and defaults

**Settings → Privacy & Redaction** controls the default categories and Markdown marker. Changes apply to the next scan. Explicit category choices take priority. Review is required. Model storage stays in **OCR & Languages** and app storage in **General**.

- Images use the oriented source pixel grid. OCR matches cover entire intersecting words with a two-pixel margin. Manual boxes use the displayed coordinates mapped back to source pixels. The output is a fresh 8-bit RGBA PNG with opaque black selected pixels. EXIF, thumbnails, text chunks and ICC profiles are omitted. Color-managed images may look different because no profile conversion is performed. Transparent pixels outside marked regions can still contain RGB data. Animated and unsupported color formats are rejected.
- Markdown uses the source, including headings, tables, code, comments, links and front matter. The default marker is `[REDACTED]`. It may be escaped in labels, encoded in link destinations or quoted in front matter. A plain YAML scalar containing a replacement is quoted as a unit when needed, including inside flow lists. Check complex multiline scalars, tags and anchors manually. Overlapping accepted spans are replaced once. Source outside those spans stays unchanged. Complex nested syntax, malformed input or a selection containing structural delimiters can require manual correction. Check the source and rendered result. Referenced assets are left untouched. No links or images are fetched.
- Review limits include 2 MiB per Markdown source, 2,048 suggestions per file and a shared 96 MiB preview and text budget. Split large batches when needed. The image decoder limits inputs to 24 megapixels and 16,384 pixels per side.
