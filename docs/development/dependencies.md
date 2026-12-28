# Cargo dependency review

[ReadyDrop](../../README.md) · [Guides](../README.md)

Reviewed 2026-12-27. The desktop maintainer owns this list. Recheck on
2027-01-20 UTC or sooner on any advisory or relevant upstream release.
Run `cargo deny --locked fetch` and `python3 .github/scripts/check_advisories.py`.
The raw scan remains visible. The PR gate only tolerates the four exact
indirect maintenance findings below until the review date. Verify the three
target trees with `cargo tree --locked --target <triple> -i <crate>@<version>`
before revising the gate. Retest Persian shaping, fallback, desktop drag,
clipboard, accessibility events and portal dialogs on affected desktops.

## ACCEPTED FOR DEVELOP — UPSTREAM DEPENDENCY

These are open maintenance risks. RustSec identified no separate
vulnerability in these four crates at the review date. This decision covers
neither other advisories in their graphs nor distribution.

| RustSec | Crate | Platforms and constraints | Remaining risk and next step |
|---|---|---|---|
| [2026-0192](https://rustsec.org/advisories/RUSTSEC-2026-0192.html) | ttf-parser 0.25.1 | macOS, Windows, Linux. GPUI 0.3 requires ^0.25 directly. Linux gpui_renderer_wgpu also uses it. Both ReadyDrop and the renderer use cosmic-text 0.19 → fontdb ^0.23. | Font parsing lacks maintenance. Cargo rejected fontdb 0.24. Moving one consumer to skrifa cannot remove the GPUI paths. Track GPUI and cosmic-text releases together. |
| [2026-0371](https://rustsec.org/advisories/RUSTSEC-2026-0371.html) | zbus_names 4.3.5 | Linux. zbus 5 and AT-SPI still use the standalone crate. | Unmaintained name validation. Track migration to zbus 6 names across the desktop stack. |
| [2026-0370](https://rustsec.org/advisories/RUSTSEC-2026-0370.html) | zvariant 5.15.1 | Linux. zbus 5, zbus_names and accesskit_atspi_common require the 5.x representation. | Unmaintained wire format code. Recheck migration to zbus 6 wire types. |
| [2026-0372](https://rustsec.org/advisories/RUSTSEC-2026-0372.html) | zvariant_derive 5.15.1 | Linux. zvariant 5 requires its matching derive macros. | Build-time code generation will receive no maintenance. Retire with the wire types. |

GPUI Linux 0.3 pins ashpd ^0.13 and accesskit_unix ^0.22. Cargo rejected
ashpd 0.14.3 and accesskit_unix 0.24.2. Even the latter still requires
zbus ^5.19, and AT-SPI proxies and common types require 5.x.
Preserve X11, Wayland and accessibility. An additional direct dependency
cannot migrate these consumers.

## Requires action before promotion to main

[RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724.html)
affects Linux D-Bus availability. The 6.6.0 path through oo7, ashpd 0.14
and notify-rust now resolves to 6.9.0. **5.19.0 remains affected.**
Cargo rejected 6.9.0 for the 5.x consumers above. The desktop maintainer
must recheck [upstream](https://github.com/z-galaxy/zbus/issues/2264) for
a supported backport or compatible parent upgrades before promotion to main.
Re-run the scan and test AT-SPI and portal success and cancellation on Linux.
The [development merge](https://github.com/madebydaniz/readydrop/commit/3ae5bb4a8087d353186b420f00549265c4084667) recorded a one-time risk decision after the [advisories failure](https://github.com/madebydaniz/readydrop/actions/runs/52170839695). The following [develop build](https://github.com/madebydaniz/readydrop/actions/runs/52182338634) skipped that job. Recheck by 2027-01-20 UTC and verify a supported fix before promotion. There is no distribution approval or ongoing advisory exception.

## Removed

[RUSTSEC-2024-0370](https://rustsec.org/advisories/RUSTSEC-2024-0370.html)
affected proc-macro-error 1.0.4. Updating GTK 3 bindings to 0.19 and
Windows drag to 2.2 together removed both gtk3-macros and glib-macros
paths to that crate. No GTK 4 migration was needed.

The refreshed registry also marked GTK's field-offset 0.3.6 as yanked.
The existing 0.3 requirement now resolves to 0.3.8. The advisory gate
rejects yanked packages independently of maintenance notices.
