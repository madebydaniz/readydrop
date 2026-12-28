# Update publisher guide

[ReadyDrop](../../README.md) · [Guides](../README.md) · [Platform guides](../README.md#platform-guides) · [Windows assessment](../windows/distribution.md)

All commands below stage local files. Publishing, Store enrollment and signing service enrollment are separate decisions. Never run a signing command against a checkout or SDK supplied by an untrusted pull request.

The examples assume an authorized internal signing environment. Set `RD_STAGE` to a new, private staging path outside the checkout. Use separate paths per platform. For Windows, set `RD_KEY_FILE` to the protected key file path. Do not put key contents in the command line.

## Version and trust

The display version comes from Cargo. `scripts/package/release.json` sets an integer build, the previous public floor, deployment targets and base URLs. Before shipping, advance the ledger, keep the display version nondecreasing and choose a build strictly greater than every published build in that channel. A git revision identifies source. Rebuilding the same number is suitable only before distribution. The build remains within the Inno version field. DEB ordering also uses the display version. Confirm `dpkg --compare-versions` before staging.

Run the native installer build from a clean reviewed checkout as described in `scripts/package/README.md`. `--site` points to the Pages base. `--downloads` points to the Releases download prefix. Use HTTPS. The default internal site is a planned location. It is not live. `--channel stable` on Windows and macOS requires `--public-key` with a separate stable public key. Keep staging roots, keys and release approvals separate per channel. The test-key pin in `internal.pub` is public.

- Keep private keys in the owner's protected Keychain, encrypted removable storage or a restricted signing host. Never put key material in an argument, a client, a workflow variable, a log or an artifact. Disable shell tracing. Keep two encrypted offline backups in separate locations. Store passphrases separately. Record the public key, role, owner, channel and recovery instructions. Test restoring in isolation by signing a disposable file and verifying against the pinned public key.
- Generate keys **once per trust domain**, outside package builds. The project internal Ed25519 public key works with both supported tool formats. Use distinct accounts for internal and stable. For a shared project key, securely provision the WinSparkle signer with the compatible exported seed through offline storage. Verify the public value before use. A compromised key requires a new trust decision. Do not silently rotate keys in an installed base. Keep the prior feed accessible and prepare a verified installer for recovery.
- The CI transport recipient encrypts temporary test artifacts. It never authenticates application updates. Disposable Windows and APT integration tests create their own fixture authorities for an entire isolated upgrade pair. The ordinary candidate is built separately and never trusts a fixture authority.

## macOS

Use the [Sparkle tools](https://sparkle-project.org/documentation/) from the pinned SDK. On a trusted signing host use `generate_keys --account ACCOUNT` once, then `generate_keys --account ACCOUNT -p` to obtain the public pin. For backup, use `generate_keys --account ACCOUNT -x PATH` on an encrypted volume with restrictive permissions. Test restoration with `-f` in an isolated keychain. Keep the private file outside the checkout.

```sh
python3 -B scripts/package/feed.py target/candidate "${RD_STAGE:?}" notes.txt --account ReadyDrop-internal-qa
```

The tool checks the pin and embedded manifest, verifies the bundle, archives it with ditto, signs and verifies the ZIP with `sign_update` and signs the appcast. [Sparkle settings](https://sparkle-project.org/documentation/customization/) enable verification before extraction. A lab build checks the same payload signature. For future public distribution, sign nested helpers and the app using `RD_DEVELOPER_ID`. Use an authorized notarytool profile via `RD_NOTARY_PROFILE`, verify the ticket, and separately notarize and validate the app used in the ZIP before signing the final archive. Test a genuine downloaded DMG and update with Gatekeeper enabled on a clean machine.

## Windows

Use [WinSparkle](https://github.com/vslavik/winsparkle/tree/v0.9.4) from the pinned ZIP. For a dedicated Windows signing domain, run `winsparkle-tool generate-key -f PATH` once on a protected volume. Use `winsparkle-tool public-key -f PATH` to verify the configured pin. For the shared internal account, use the matching protected key instead. Verify Setup and any optional Authenticode signature before running the publisher.

```powershell
python -B scripts/package/feed.py target/candidate "$env:RD_STAGE" notes.txt --key-file "$env:RD_KEY_FILE"
```

This signs and verifies the final EXE with the official tool. The [appcast](https://github.com/vslavik/winsparkle/wiki/Appcast-Feeds) targets Windows x64. Direct updates require a user decision. Never distribute a lab installer, which is built specifically for automated local tests. For future Authenticode configuration see `RD_SIGN_THUMBPRINT` and `RD_TIMESTAMP_URL` in the packaging guide.

## Linux

Use an isolated persistent GnuPG home on the signing host. Generate a dedicated passphrase-protected signing key for each channel once. Back up the secret key and revocation material offline. Record and independently distribute the full fingerprint. Verify a restored key by signing and checking a fixture index. Never enroll a global trusted key or send a sudo password to ReadyDrop.

```sh
python3 -B scripts/package/apt_repo.py "${RD_STAGE:?}/pages" "$RD_FINGERPRINT" target/candidate/delivery/*.deb
```

Run on a trusted Linux host with dpkg, apt-utils, GnuPG and gpgv. Select a fresh root and the correct channel and signing fingerprint. Keep at most two versions with a combined payload under 400 MB. The flat repository includes `Packages`, `InRelease`, `Release.gpg` and a public key. Inspect the DEB control fields, check `gpgv` and test a real upgrade. Refresh the signed index before its 30-day expiry. Replace the staged tree atomically. Keep a last-known-good copy for rollback. See [client enrollment](../linux/index.md).

Run the following renewal job weekly on the offline signer per architecture, with a separate root, signing identity and independently authenticated keyring hash per channel. Always use the current approved immutable snapshot. The job verifies both prior signatures, index and package hashes. It emits fresh metadata in an empty staging directory. Alert on failure and leave the prior tree intact. No public schedule or publication is enabled here.

```sh
python3 -B scripts/package/apt_repo.py "$NEW" "$SIGNER" --channel "$CHANNEL" --renew "$PRIOR_APT" --keyring-sha256 "$PIN"
```

For planned rotation add `--next-key "$SUCCESSOR"` with the verified successor fingerprint on the first renewal. Roll out the new combined keyring using the authenticated installer and its independently supplied new pin while still signing with the old key. Verify adoption before switching the signer to the successor and removing the retired key in the next enrollment. If a key is compromised, stop delivery and bootstrap from an independent trust channel. Hosted QA keys expire and are destroyed after use. Issue a new QA snapshot before expiry.

## Hosting without a paid service

- Stage `docs/` at the Pages root with `updates/<channel>/<target>/appcast.xml`, Linux `updates/<channel>/linux-{x64,arm64}/apt/` and `notes/<channel>/index.html`. Use a static Markdown renderer and preserve relative links. Serve appcasts and signed bytes unchanged. The feed script stages notes per channel. Use the same reviewed notes for every target. For an APT-only rollout stage the same notes path explicitly.
- Keep installers, update archives, matching notices, `runtime.json`, `SHA256SUMS` and corresponding `Video-Sources.zip` under the matching Releases tag `<channel>-<version>-<build>`. Use distinct asset names per target when a release contains multiple packages. Verify all enclosure URLs, byte lengths and signatures **before** activating the feed. Keep each [release asset below 2 GiB](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases).
- Use a separate public distribution repository when required. An authenticated source checkout must never be embedded in the client. A [Pages site](https://docs.github.com/en/pages/getting-started-with-github-pages/github-pages-limits) has a 1 GB site limit and a soft 100 GB monthly bandwidth limit. Watch package downloads and [Git's 100 MiB file limit](https://docs.github.com/en/repositories/working-with-files/managing-large-files/about-large-files-on-github). Deploy a generated Pages artifact if a DEB exceeds that file limit. Do not accumulate binary history in the source repository.
- Internal candidate artifacts are encrypted, retained for three days and used only for review. Keep `RD_CANDIDATE_RECIPIENT` unset outside a packaging window. Use standard hosted runners on the public repository. Recheck [billing and storage](https://docs.github.com/en/billing/concepts/product-billing/github-actions) before enabling workflows in another repository.
- A future `readydrop.madebydaniz.com` host can serve the same tree. First deploy identical assets there and verify certificates and redirects. Keep the old URL working while a signed transition build points new clients to the new host. APT users must also update their configured source. No DNS change is needed now.

## Verification

Run the repository Rust and UI gates. Check clean install separately from upgrade. For a local loopback test, use `--test-profile` pointing to a dedicated temporary directory named `ReadyDropLab`, `--site http://127.0.0.1:PORT` and consecutive `--test-build` numbers within the ledger. Install the lower build. Serve only the staged `pages` and `releases` trees at the configured base. A lab-only `--qa-update` invocation requests the update and accepts it automatically to exercise the real verifier. Production builds omit this path. Check rejection of corrupted and incomplete payloads, incompatible targets, interrupted requests, disk exhaustion and denied authorization. Observe running jobs, single instance, profile identity, shelf references and OCR state before and after. Never substitute packaging checks for an installed GUI test.
