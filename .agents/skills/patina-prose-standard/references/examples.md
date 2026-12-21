# Prose examples

Examples illustrate editing decisions. Check the actual contract before borrowing a claim.

## Keep the invariant

Original

> After round three, we added the generation check so this is now safe.

Revision, after verifying the failure mode

> Check the generation before publishing. A late result can otherwise overwrite a newer one.

Delete review rounds, unresolved plan references, temporary PR language, “probably fine” and reasoning transcripts. If nothing beyond ordinary control flow survives, delete the comment. Preserve a necessary decision, reason and consequence in the place future readers will look for it.

These details can look historical but affect current behavior.

- “The old connection drains before the new connection accepts requests.” Keep both states and the order. Preserve any rejection guarantee after disposal.
- A measured limit needs its unit, scope and calibration evidence. A counterfactual can explain why a regression test fails without a guard.
- Keep resolvable Issue references, owned TODOs, external standards and local exceptions such as a lint suppression reason.
- Replacing “must” with “usually” changes the rule. Check negative guarantees, timing, permission scope and exceptions after shortening.

## Match the surface

| Surface | Useful content |
| --- | --- |
| Public Rust or JavaScript API | What the caller cannot infer from the signature, including ownership, cancellation, rejection, timing, durability and side effects |
| Internal or test comment | Why a race needs this ordering, why a real entry path matters, or why the fixture handles a platform differently |
| Diagnostic | Failing subject, violated constraint and actionable recovery |
| Review finding | Trigger, observable consequence and evidence |
| Working plan | Status, owner, evidence, deviations, remaining work and completion conditions |
| Local skill | Trigger, task-specific decisions and the references needed to resolve them |

## Check privacy claims

“No activity data ever leaves the computer” could hide an optional integration. Verify what leaves, where it goes, the default, how to disable it and what can remain afterward. Distinguish [remote status snapshots](../../../../docs/examples/remote-status-protocol.md) from [backup transfers](../../../../docs/architecture.md#备份与恢复). For the [sample status receiver](../../../../docs/examples/remote-status-bridge.md#公开展示与留存), disabling uploads leaves the latest state publicly readable. Avoid personal account paths, real records and credentials in examples.

## Release wording

Turn a list of files and tests into one demonstrable user outcome, for example “After a failed backup replacement, the previous database remains available.” Check that the issue existed in the last public version before calling it a fix.

For desktop drafts, align the Chinese summary and both in-app note fields by meaning. The [renderer](../../../../tools/xtask/src/release/changelog.rs) bolds the whole GitHub synopsis. Check the rendered result before adding markup to source fields. Web Sync has a [separate release format](../../../../extensions/web-sync/docs/release.md#版本与发布说明). Leave published text intact during routine draft edits.
