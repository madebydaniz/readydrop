# Windows

[ReadyDrop](../../README.md) · [Guides](../README.md) · [All platforms](../README.md#platform-guides) · [Update settings and backup](../shared/index.md)

These instructions cover internal builds. No public installer or live update channel is available.

## Direct installation

Use the x64 Inno installer on Windows 10 build 19041 or newer. Sign in as the account that will use ReadyDrop. Complete Setup and open ReadyDrop from Start. The default installation is `%LOCALAPPDATA%\Programs\ReadyDrop`. Remove the app from **Settings → Apps → Installed apps**. Your profile remains in `%LOCALAPPDATA%\ReadyDrop`.

The internal installer has no commercial Authenticode signature. Windows may show an unknown publisher or block a download through SmartScreen or local policy. Respect that decision. Check the source and verify the download separately. An update signature does not replace Authenticode.

## Updates

Direct installations use WinSparkle. Review the offer, allow the download and choose to install. Setup replaces the same per-user application. Use the same install location and keep the same Windows account. The application and helper binaries should be closed before manual replacement.

The proposed MSIX version delegates updates to Microsoft Store. A packaged process does not load WinSparkle. Keep installations separate. Store packaging can redirect application data and uninstall may remove redirected data. Back up before removing or switching channels. Cross-channel migration is unverified.

See the [distribution assessment](distribution.md) for missing Store and signing requirements.
