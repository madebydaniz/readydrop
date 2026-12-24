# Smart Redaction

Use **All Actions → Smart Redaction** to review static JPEG, PNG or WebP images and UTF-8 Markdown files (`.md`, `.markdown`). Select specific items first to limit the batch. With no explicit selection the action uses eligible shelf items. After **Deselect all**, choose at least one item to continue.

![Smart Redaction on macOS with seven categories, an optional exact phrase and the current shelf selected](images/smart-redaction.png)

## Review a copy

1. Choose categories and optionally enter an exact phrase. Set **Show result** to this shelf, a new shelf or the file manager. Only the file manager needs a folder.
2. Choose **Scan**. The app scans locally and never tests credentials against a service. Image recognition uses the installed languages from **OCR & Languages**. To mark images by hand without running OCR, clear all categories and leave the phrase empty.
3. Use **Previous** and **Next** to review each file. Check or uncheck individual suggestions, or use the selection controls for the current file. **Find all** adds literal, case-sensitive matches in the current text. It keeps existing decisions. A phrase entered before scanning applies across files. The app keeps phrases in this review only.
4. Switch between **Before** and **After**. On images use **Zoom** to cycle through 1×, 2× and 4× and scroll to inspect details. In **Before**, drag to draw a box. Drag a blue box to move it. Use **Delete** next to its coordinates to remove it. Reject an inaccurate OCR suggestion and draw a replacement.
5. Check **I reviewed this file** for each readable input. Editing a decision clears that acknowledgement. **Apply** needs at least one accepted region or match. Files without a selection are skipped.
6. Reopen each saved copy and inspect it before sharing. A successful export confirms file creation. Recognition can miss content or select the wrong words, including when there are no matches. Check filenames and linked files too.

A copy uses the original stem followed by ` - Redacted` and a collision-safe suffix if needed. Current Shelf replaces the matching shelf reference. The original stays on disk. Cancellation retains already published copies. Retry skips those copies and uses the original settings snapshot. A changed input requires a new scan and review. For a replaced file with a different identity, add the replacement again.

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
- Markdown uses the source, including headings, tables, code, comments, links and front matter. The default marker is `[REDACTED]`. It may be escaped in labels, encoded in link destinations or quoted in front matter. Overlapping accepted spans are replaced once. Source outside those spans stays unchanged. Complex nested syntax, malformed input or a selection containing structural delimiters can require manual correction. Check the source and rendered result. Referenced assets are left untouched. No links or images are fetched.
- Review limits include 2 MiB per Markdown source, 2,048 suggestions per file and a shared 96 MiB preview and text budget. Split large batches when needed. The image decoder limits inputs to 24 megapixels and 16,384 pixels per side.
