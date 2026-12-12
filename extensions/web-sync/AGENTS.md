# Patina Web Sync

Follow the [repository instructions](../../AGENTS.md). Run extension commands from `extensions/web-sync/`.

- For browser events, permissions, pairing, UI, localization and tests, consult [development](docs/development.md). Edit `src/shared/` and `locales/` for shared behavior and copy. Run `npm run i18n:generate` instead of patching generated files.
- For data or protocol changes, check the [shared protocol](../../docs/web-sync-protocol.md), [privacy policy](PRIVACY.md) and [store disclosures](STORE_LISTING.md). Keep destinations local. Never include private tab data or real credentials in fixtures, diagnostics or screenshots.
- For packages, version checks, store submissions and tags, consult [extension releases](docs/release.md). Extension releases are independent of desktop releases. AMO signing, store operations and publication each require explicit authorization. Never sign a listed release locally.

Run `npm run check` before committing extension changes. Also run `npm run release:check` for manifests, package scripts, workflows, signing, packaging or asset names. Report skipped checks and reasons. Keep credentials, `dist/`, `dist-release/` and `web-ext-artifacts/` out of version control.
