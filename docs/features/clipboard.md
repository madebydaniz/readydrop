# Collect clipboard content

[ReadyDrop](../../README.md) · [Guides](../README.md)

Use **Paste** on a shelf, or **Shelf from Clipboard** in the macOS menu. On Windows and Linux choose **Shelf from Clipboard** from a compact shelf’s action menu. It opens a new shelf. On macOS set the destination to a new shelf, a visible shelf or the last closed shelf where offered. If the requested shelf is unavailable a new one opens.

| Clipboard content | What the shelf holds | How to use it |
| --- | --- | --- |
| Local file, folder or file URL | A reference to the original | Drag it into a file destination. Moving the original can break the reference. |
| Screenshot or copied bitmap | A managed image that can keep transparency | Copy to an image editor, resize it, recognize text or add it to a PDF. |
| One complete HTTP or HTTPS URL | A link | Copy it to an address field. Collecting a link does not fetch the page. |
| Notes, including a URL within a sentence | Unicode text, including line breaks | Copy the text into an editor. Text does not become an image because a URL ends in .jpg. |

For alternate representations of one item, usable file references take priority over an image, then a link or text. An app offering several representations can therefore give a different result from pasting into a text editor.

## Send the right representation

Check the selection count. Copy a single text item to get its contents. On macOS, **Copy file paths** is available when the shelf contains only external items. Look in **All Actions** unless you have moved the command to the main menu. **Copy text contents** combines readable text files and can skip folders, binary files and empty input. For PDF or image text, use [Extract Text](ocr.md). Mixed selections can require a file-based handoff. Verify the number received. An editor may accept just one type.

macOS supports native pasteboard representations. Allow clipboard access only when you intend to paste. File drag on Windows and X11 does not imply the same rich multi-item behavior. Wayland also depends on the compositor. If a target rejects a drop, try Copy or a file destination.

## Retention

Managed images, links and notes can survive closing the window and restarting through pins and history. Treat the [local profile](../shared/index.md) as sensitive. Clearing the clipboard or closing the shelf does not securely erase stored content. Review **Settings → General → App data** before cleanup.
