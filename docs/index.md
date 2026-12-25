# ReadyDrop

Choose the guide for the package you installed. This documentation describes internal candidates. There is no public update service yet.

| Platform | Direct package | Update route |
| --- | --- | --- |
| [macOS on Apple silicon](macos/index.md) | DMG, macOS 14+ | Sparkle 2 |
| [Windows x64](windows/index.md) | Per-user Inno Setup, Windows 10 build 19041+ | WinSparkle |
| [Ubuntu 24.04 amd64](linux/index.md) | DEB | Signed APT repository |

Builds before the updater need a [one-time installer upgrade](shared/index.md). The [Windows guide](windows/index.md) also explains the proposed Store channel and its verification requirements.

- [Update settings, troubleshooting and data](shared/index.md)
- [Builds, signing keys and distribution](development/index.md)
- [Store and direct signing assessment](windows/distribution.md)

Use relative links between guides. Add user guidance with each feature change. Put real screenshots in the corresponding platform's `images/` directory and remove identifying information before committing them.
