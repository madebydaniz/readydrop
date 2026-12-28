# Updates and app data

[ReadyDrop](../../README.md) · [Guides](../README.md) · [Platform guides](../README.md#platform-guides) · [Convert documents to Markdown](markdown.md) · [Smart Redaction](smart-redaction.md)

## First upgrade

Quit your old version after work finishes. Install the first updater-enabled package for your operating system under the same user account, in the same location and through the same distribution channel. An older copy without an updater cannot fetch its own replacement. Keep a backup of the profile and important original files.

**About** shows the version and build, for example `0.1.0 (203)`. New profiles save a random ten-character ID with uppercase letters and digits. Copy uses exactly what you see. Older test profiles keep their original identity file and use a stable ten-character code derived from it. Keep the file for recovery. Short IDs can collide and must never be used for authentication. The package manifest lists the channel, platform and minimum OS.

## Check for updates

Open **Settings → General → Updates**. **Check for Updates…** is also available in the app menu on macOS and the shelf action menu on Windows and Linux.

- Automatic checks start disabled. Enabling them schedules a check while the app runs. Turning the switch off stops future checks. A check already in progress may finish. Checks run roughly daily and again on launch when enabled.
- Read the release notes before installing. The native updater on macOS or Windows presents the offered version and handles downloading. Decline or postpone if you need more time. On Linux, compare the APT candidate, download and authorize installation through the system. See [Linux setup](../linux/index.md).
- Checking and downloading can overlap other work. When you accept installation, let active jobs and queued automation finish. If you cancel a job, wait for the worker to exit. Installation needs a successful shelf checkpoint. A waiting installer can stay pending if you keep adding work.
- Restart when ready. An accepted Sparkle install may relaunch immediately. Direct Windows Setup offers to launch the new copy. Linux can continue to show a restart action after installation. Closing the app manually during a job can lose in-memory work. There is no durable automation queue or automatic job resume.
- If a check fails, restore connectivity, check disk space and permissions, then use **Retry**. If a signature check fails, keep the existing version and contact the distributor. Never disable verification. The internal feed can be unavailable outside a test session.

The operating system assesses first-install trust. For later direct downloads the updater checks the package signature against its configured public key. A valid update signature does not establish the identity of the first installer. A Microsoft Store package delegates updates to the Store.

## Preserve your data

Open **General → App data → Manage** to inspect space used by history, managed content, results and OCR models. After **Clear History**, ReadyDrop measures the size again automatically. Reopening **Manage** also starts a fresh measurement. Clearing history keeps pinned shelves, originals and backups. It does not purge managed content. The same sheet links to the data location and OCR languages.

| Profile entry | What to keep |
| --- | --- |
| `profile-schema.json` | Configuration compatibility. See [migration and recovery](../development/profile.md). |
| `installation-id` | Stable local identity |
| `appearance.json` | Theme, update preferences and platform-specific display settings |
| `history.json` | Shelf identities, references, pins and recovery state |
| `archives.json` and `flows.json` | Archive options, defaults, recipes, presets and languages |
| `Content/` and `Results/` | Managed clipboard items and generated outputs |
| `OCR/models-v1/` | Added models and removal records, including `removed.json` |

Quit before copying or restoring the whole profile. Keep external files in place. A shelf reference is not a backup. Platform preferences and secrets held in the OS credential store may live outside the profile. Avoid copying lock files into a running session. See the [macOS](../macos/index.md), [Windows](../windows/index.md) or [Linux](../linux/index.md) guide for the location.
