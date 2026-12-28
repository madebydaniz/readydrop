# Contributing to ReadyDrop

[Build the app](docs/development/build.md) and reproduce the behavior on a disposable set of files. For an issue, describe the OS, session type, app revision, steps, expected result and observed result. Replace private paths, clipboard contents and documents with a small synthetic example. Never include passwords, tokens or unredacted sensitive material.

1. Start a focused feature branch from current `develop`. Keep unrelated changes separate.
2. Keep behavior in the feature, reusable controls in `src/ui/components/` and native integrations in `src/platform/`. Test the user-visible path and update its guide. Check keyboard operation, narrow layouts, both themes and right-to-left labels when a control changes.
3. Run the [relevant checks](docs/development/build.md#checks). Record which OS and runtime you used, failures, skipped checks and manual steps still needed.
4. Sign commits. Use a single imperative Conventional Commit subject of at most 70 characters, for example `docs: explain archive exclusions`. Target `develop` in your pull request. Respect required checks and review.

For documentation, keep English at the root and update both [translations](docs/README.md) together. Use local, optimized screenshots of synthetic data. Keep raw media and review reports outside Git. Verify relative links from each location and check GitHub-compatible Markdown at phone and desktop widths.
