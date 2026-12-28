# Windows distribution assessment

[ReadyDrop](../../README.md) · [Guides](../README.md) · [Windows guide](index.md) · [Publisher procedures](../development/index.md)

## Microsoft Store

Microsoft describes new registration flows with waived registration fees for [individuals](https://learn.microsoft.com/en-us/windows/apps/publish/whats-new-individual-developer) and [companies](https://learn.microsoft.com/en-us/windows/apps/publish/whats-new-company-developer). Confirm the applicable market and onboarding route before relying on zero cost. Choose the correct legal publisher from the start. [Partner Center](https://learn.microsoft.com/en-us/windows/apps/publish/partner-center/open-a-developer-account) requires identity verification. Companies may need business documents and domain verification.

| Area | Current evidence | Before submission |
| --- | --- | --- |
| Identity | `Package.appxmanifest` declares a full-trust desktop app, Windows App Runtime 2 and a system AI capability. The local publisher is a placeholder for Store purposes. | Reserve the product, use assigned identity and publisher, map versions to monotonically increasing MSIX versions, align the SDK dependency and justify or remove restricted capabilities. |
| Tray and startup | Windows opens a shelf. The macOS status item and login control are platform-specific. No Windows tray or startup task is declared here. | Test launch, last-window exit, reopen and one instance. Do not promise login startup. |
| Node and FFmpeg | CI packages a debug executable, assets and OCR runtime for a MakeAppx layout check. The direct installer contains video helpers too. | Stage the release executable and both complete runtimes. Verify child process launch, binary licensing, model downloads, resources and write locations in an installed MSIX. |
| Files | Full-trust does not prove that clipboard, drag, watch folders and native pickers behave identically under package identity. | Test local, network and protected folders, permissions and recovery. |
| Data | The direct profile resolves via the current user's local data directory. [MSIX virtualization](https://learn.microsoft.com/en-us/windows/msix/msix-containerization-overview) may change its effective location and lifetime. | Test install, update, uninstall and backup. Explicitly test migration before offering it. |
| Servicing | A process with package identity routes to Store updates. Ambiguous identity fails closed for Inno. | Run Windows App Certification Kit, test update through a private flight after authorization, complete listing, support, privacy, age ratings and certification. |

There is no approved listing or installed Store test. Use Store-managed MSIX for this route. Direct EXE distribution and its signing requirements remain separate.

## Direct signing

The [SignPath Foundation conditions](https://signpath.org/terms) require active open-source maintenance, an existing release of the relevant product, public functionality documentation, eligible licensing, MFA, defined author/reviewer/approval roles and a public code signing policy. Check privacy and third-party data disclosures. Foundation-issued certificates identify the foundation as publisher and signing is subject to its controls.

ReadyDrop has an MIT license. This alone does not establish eligibility. At review time the repository had no public GitHub release. Inventory the bundled FFmpeg build, Node, WinSparkle and other third-party code and obtain an explicit ruling on eligible artifacts. Never request signing of unrelated upstream executables under the project's identity.

The existing optional SignTool path can use a certificate available to the Windows signing host. A future SignPath integration would separately require acceptance, verified build provenance, approved artifact and signing policies, restricted credentials, a signing approval step and verification of returned binaries. Sign the finished Setup file before signing its exact bytes with WinSparkle. No application, certificate or integration with a live signing service has been made.
