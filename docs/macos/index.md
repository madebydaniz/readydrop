# macOS

[All platforms](../index.md) · [Update settings and backup](../shared/index.md)

## Install and remove

Use the Apple silicon DMG on macOS 14 or newer. Quit ReadyDrop, mount the image and drag ReadyDrop.app to Applications or your writable Applications folder. Eject the image and launch the installed copy. Avoid running updates from a read-only image. To remove it, quit and move only the application to Trash. The profile lives in `~/Library/Application Support/ReadyDrop/`. macOS also stores native preferences separately.

Internal builds use ad hoc signing. A downloaded copy may be blocked by Gatekeeper. Stop if macOS refuses the package. Local development tests cannot establish trust on another Mac. Public direct distribution still needs a Developer ID Application identity and Apple notarization. See [Apple's distribution guide](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution).

## Update

Use the menu bar or **Settings → General → Updates**. Sparkle displays release notes and requests your decision to install and relaunch. The signed update archive contains the application bundle. If authorization is required, use the macOS prompt. Never enter an administrator password in ReadyDrop.

![General settings in German with automatic checks enabled and current-version status](images/updates.png)

The screenshot shows a local Dark Mode test against an isolated feed. The public feed is not enabled.
