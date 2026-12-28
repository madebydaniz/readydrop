# Profile compatibility and recovery

[ReadyDrop](../../README.md) · [Guides](../README.md)

The decimal integer in `profile-schema.json` is the index of the next migration in `src/app/profile.rs`. It is independent of the display version, updater build and OS. An absent marker denotes schema 0. Only an absent or empty directory is fresh. A pre-existing empty instance lock denotes previous use.

## Startup and ownership

Every normal and file-open launch passes through `app::run` and `profile::acquire`. Reject unsupported versions before creating a lock, take exclusive ownership of `readydrop.lock`, then check again under the lock. A second owner exits. An empty profile needs a durable first-run intent before setup can start. Recovery and typed preflight precede onboarding writes, identity creation, settings, history recovery, helper setup and update checks. No schema grant implies completion. A damaged onboarding marker has its own explicit recovery action that copies the original before restarting setup.

| State | Owner and role | Adoption |
| --- | --- | --- |
| `appearance.json` | Settings Profile, theme and update opt-in. Non-Mac builds also keep language and sort here | Typed check |
| `installation-id` | Profile identity, including legacy ID formats | Validate only. Generate missing IDs during normal initialization |
| `archives.json` | Archive Defaults, compression, exclusions and password mode | Typed check. Secrets remain in OS credential storage under the existing service and account |
| `flows.json` | Flow Store, recipes, defaults, OCR choices, video presets and Watch, redaction preferences | Use the same decoder and validation as the editor |
| `history.json` | History, open snapshots, recent shelves, pins, references, sorting, overrides and archive retry | Add only missing IDs and folder-index arrays to legacy JSON objects. Keep other fields. History retention runs later |
| `first-run-v1.json` | FirstRun and onboarding Progress | Keep terminal states, pending choices and route. Unsupported data stops activation |
| `OCR/models-v1/removed.json` | Model manager, explicit removal set | Check the set before seeding. Leave model data in place |
| `Content/v1`, `Results` | Managed payloads and successful products | Never import, back up or delete payloads during adoption |
| macOS preferences | Activation and interaction, language, hotkeys, behavior, sort, native integration | Remain in native domains. No credential, permission or defaults export |

## Commit and retry

Steps operate on typed-checked bytes in memory. Only changed stores receive a private, content-addressed `.migration-<name>-<old SHA256>.bak`. An existing copy is reusable only if identical. A collision stops the operation. Schema 1 can affect only one store. Repeated recovery of the same original reuses its backup.

Before any replacement, persist a journal of allowed store names and old/new hashes. Sync and verify each same-directory atomic write. Revalidate results before publishing the version last. On restart, a journal below its target rolls back matching changes before retry. A journal at its target is cleared only after verifying the committed state. Divergent bytes, an invalid backup or a newer schema stop activation. Correct access or free space and retry. Preserve all originals and recovery files when diagnosing an error. Never delete the schema marker to force compatibility.

## Next migration

Append a function to STEPS in order, never renumber or edit an applied step. Accept and validate the previous representation, preserve unrecognized values and keep unrelated bytes identical. Update the validator to understand both states at the right boundary. The registry currently edits existing named JSON stores only. Extending it to add or remove a store requires explicit absence and rollback handling first. Add sanitized input, expected semantic and byte checks, interruption tests and old-reader checks. Exercise fresh and repeated startup as well as an upgrade skipping intermediate versions. The second step in the tests is synthetic.

## Downgrade and restoration

Quit all writers. Keep a private, verified copy of the complete current profile including the journal and backups. For rollback, select the consistent snapshot taken **before** the upgrade. Restore into an empty sibling directory and verify file hashes, references and access rights. Keep native preferences and OS key references in the matching user context. Never copy secrets or overwrite external originals. Validate with the intended old reader on an isolated copy, then switch the inactive profile directory as one unit. Retain the displaced copy until data and references have been verified. A migration backup covers only its changed store. It cannot replace a full snapshot or recover subsequent edits. Readers predating this guard may ignore a future version marker.
