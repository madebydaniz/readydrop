# Create a protected archive

[ReadyDrop](../../README.md) · [Guides](../README.md)

Select the files and folders to send. Choose **Create Archive…** in **All Actions** on macOS or directly in the shelf menu on Windows and Linux. Check the content preview before creating the archive. A file inside an included folder can already be covered.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/archive.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/archive.webp"><img src="../screenshots/en/light/archive.webp" width="518" alt="Archive file name, destination, password and more options"></picture></p>

1. Choose ZIP for broad compatibility or 7z when the recipient has a suitable extractor. Choose the destination and a distinct name.
2. Under **More options** select Store, Fast, Balanced or Maximum compression. Store is useful for media that is already compressed. Inspect the content selection and exclusions.
3. Choose password protection if needed. Confirm a manually entered password or use a saved one where available. Send the password through a separate trusted channel.
4. Create the archive, open it with a compatible extractor such as 7-Zip, check the listing and extract a sample into an empty folder. Keep the originals until the recipient has verified the files.

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="../screenshots/en/dark/password.webp"><source media="(prefers-color-scheme: light)" srcset="../screenshots/en/light/password.webp"><img src="../screenshots/en/light/password.webp" width="518" alt="Manual password and confirmation fields for a ZIP archive"></picture></p>

## Exclusions

Patterns are case-sensitive. `.git` matches a name at any depth, `*.log` matches names ending in .log and `tmp/` matches folders called tmp. Paths start at each selected folder. Add or discard a pending rule, then check the preview. Up to 128 rules can be configured. Check for sensitive names even when content is encrypted.

## Protection and defaults

Both password formats use AES-256. ZIP leaves entry names visible. In 7z enable name encryption to hide them. Each file in an encrypted 7z must be smaller than 4 GB. Built-in extractors may reject encrypted archives. Test the actual receiver's tools.

Use **Settings → Archives** for defaults, shelf archive settings for that collection and the creation form for this archive alone. Saved passwords depend on the operating system's credential store. A locked or unavailable store can require manual entry. Deleting a saved password does not remove protection from an existing archive. Keep a safe recovery copy of the password. See [privacy](../guides/privacy.md).
