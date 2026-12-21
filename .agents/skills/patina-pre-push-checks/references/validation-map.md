# Validation decisions

## Grouped push

Use the user's current instructions for the whole-repository push.

1. Confirm the branch, destination, scope and outgoing commits. Honor explicit overrides. By default use the current branch's configured upstream. A PR comparison base grants no push destination. If the destination is missing, do independent work without guessing `main`.
2. Before CLI network access check tool proxy settings, proxy environment and Windows proxy without exposing secrets. Reuse applicable settings or use the current system proxy for this process only. PAC is not a proxy address.
3. Inspect earlier failed GitHub Actions on that branch. Check logs against the current code, fix remaining failures and verify. Disclose unavailable evidence.
4. Reuse coherent groups. Commit all requested changes locally by feature, page or deliverable. Include in-scope project skills. Exclude personal installer state and secrets. No per-group reconfirmation is needed. Inspect `git diff --cached --stat` and `git diff --cached --numstat` each time. On supported machines `cargo xtask ci staged` checks [index size](../../../../tools/xtask/src/ci/intake.rs). Follow [split and exception rules](../../../../CONTRIBUTING.md#43-write-clear-commits) and use verified, non-closing references.
5. Verify the final range, then push once to the requested branch. Compare its live remote SHA with local `HEAD`, even after an ambiguous network response. Never blindly retry, force or repoint. Follow the new CI run only if requested.

## Check selection

Use [quality](../../../../docs/quality.md#验证范围), [Cargo aliases](../../../../.cargo/config.toml), [xtask](../../../../tools/xtask/src/check.rs) and [Verify](../../../../.github/workflows/verify.yml) to establish coverage. Never retry quarantined targets via aliases or aggregates. Record the affected path and detection if available.

- [Docs](../../../../docs/documentation.md#验证文档). Check current links, UTF-8 and operational claims. Governance changes need docs tests and positive and negative scenarios. [PR evidence](../../../../tools/xtask/src/ci/intake/body.rs) also depends on paths. Verify compares archive links separately against the remote tip before the push or the PR merge base. An initial push without a baseline checks all archives.
- Mixed changes. Combine checks by behavior. Trace IPC guards through dispatch to actual window access and test denied callers. Test saving, restoring and failed reads for settings. Cover shared consumers and dependency checks when impacted. For [Web Sync](../../../../extensions/web-sync/docs/development.md#验证), include the desktop receiver when the protocol changes.
- [Release preparation](../../../../docs/release.md#发布前的最低验证门槛). [Version validation](../../../../tools/xtask/src/release/mod.rs) already checks the selected version’s notes. Inspect Unreleased edits directly. When blocked, compare workspace version, inheriting lock entries, dates and bilingual notes manually. Formal acceptance needs Verify on the exact main push commit. Leave assets to the release workflow.

## Evidence reuse

Reassess after a base change, rebase, formatter, generator, or toolchain change. Rerun only checks whose covered inputs, environment or risk changed. A result-only plan update can leave application evidence valid. Distinguish failed, unavailable, stale and unnecessary checks. A missing required result remains open. A zero-match filter or compilation alone cannot establish a test pass.
