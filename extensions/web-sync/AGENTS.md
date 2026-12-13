# Patina Web Sync

Follow the [repository instructions](../../AGENTS.md). Run extension commands from `extensions/web-sync/` with the [pinned toolchain](README.md#run-from-source). Install dependencies with `pnpm install --frozen-lockfile`.

- For browser events, permissions, pairing, UI, localization and tests, consult [development](docs/development.md). Edit each browser's `background.ts` for events, `src/shared/` for shared TypeScript and HTML, and `locales/` for copy. Run `pnpm run check:types` for strict checks and `pnpm run i18n:generate` to regenerate both unpacked extensions. Never edit generated files in `dist/`.
- For data or protocol changes, check the [shared protocol](../../docs/web-sync-protocol.md), [privacy policy](PRIVACY.md) and [store disclosures](STORE_LISTING.md). Keep destinations local. Never include private tab data or real credentials in fixtures, diagnostics or screenshots.
- For packages, version checks, store submissions and tags, consult [extension releases](docs/release.md). Extension releases are independent of desktop releases. AMO signing, store operations and publication each require explicit authorization. Never sign a listed release locally.

Run `pnpm run check` before committing extension changes. Also run `pnpm run release:check` for manifests, package scripts, workflows, signing, packaging or asset names. Report skipped checks and reasons. Keep credentials, `dist/`, `dist-release/` and `web-ext-artifacts/` out of version control.
