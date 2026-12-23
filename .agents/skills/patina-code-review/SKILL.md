---
name: patina-code-review
description: Check architecture, failure paths and resource lifetimes during Patina feature design, implementation, refactors and bug fixes. Also review diffs for defects and test gaps or check external PR intake. Excludes standalone simplification audits.
---

# Patina change safety

## Feature work and fixes

Start from the affected action or event. Trace it through real callers to the [owner](../../../docs/architecture.md#代码落点) of the decision and the write. Check other consumers of a shared contract. Keep the rule at its source and preserve authorization, compatibility and recovery across entry points.

For a proposal, explain the affected boundary, likely failure and how to detect it. Stay read-only. For an implementation or fix, correct the cause within scope, then check the resulting behavior through the original entry. Keep the requested delivery primary. Report unrelated risks separately.

Use the [risk map](references/risk-review-map.md) only for boundaries reached. When work repeats, waits on I/O, holds handles or subscriptions, or outlives the initiating action, follow [performance and cleanup](references/risk-review-map.md#performance-and-cleanup) even without a reported slowdown.

## Requested reviews

Review only the requested changes. Resolve the base and distinguish committed, staged, unstaged and untracked work. Keep unrelated edits out. A review grants no authority to fix, publish or change PR state.

For external PRs check the [intake gate](../../../CONTRIBUTING.md#33-pull-request-intake-gate) and [risk evidence](../../../docs/quality.md#外部-pr-的风险与证据) against the current base and head. Recheck after either changes. If intake fails or cannot be established, report the blockers and stop before full review. An intake-only question ends at that decision.

Apply the same owner and failure checks to the diff. For visible UI, check the [interaction contract](../../../docs/ui.md) and [PR evidence](../../../CONTRIBUTING.md#74-include-external-screenshots-for-ui-changes). External screenshots supplement repeatable tests. For policy changes check [document ownership](../../../docs/documentation.md#知识的归属).

Try to disprove each suspected regression using current guards and tests. Identify the assertion that would catch it at the shipped entry. Respect [local test restrictions](../../../docs/quality.md#验证范围).

Lead with verified findings in severity order. Give a precise file and line, trigger, impact and missing protection. If none remain, say so. Distinguish missing evidence from a demonstrated defect.
