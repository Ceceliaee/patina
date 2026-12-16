---
name: patina-code-review
description: Check external Patina PR intake or review diffs for defects and test gaps. Excludes fixes and simplification audits.
---

# Patina code review

Review only the requested changes. Resolve the base and distinguish committed, staged, unstaged and untracked work. Keep unrelated edits out. A review grants no authority to fix, publish or change PR state.

For external PRs check the [intake gate](../../../CONTRIBUTING.md#33-pull-request-intake-gate) and [risk evidence](../../../docs/quality.md#外部-pr-的风险与证据) against the current base and head. Recheck after either changes. If intake fails or cannot be established, report the blockers and stop before full review. An intake-only question ends at that decision.

Trace the changed behavior from its [owner](../../../docs/architecture.md#代码落点) through real callers and failure paths. Use the [risk map](references/risk-review-map.md) for the boundaries crossed. For visible UI, check the [interaction contract](../../../docs/ui.md) and [PR evidence](../../../CONTRIBUTING.md#74-include-external-screenshots-for-ui-changes). External screenshots supplement repeatable tests. For policy changes check [document ownership](../../../docs/documentation.md#知识的归属).

Try to disprove each suspected regression using current guards and tests. Identify the assertion that would catch it at the shipped entry. Respect [local test restrictions](../../../docs/quality.md#验证范围).

Lead with verified findings in severity order. Give a precise file and line, trigger, impact and missing protection. If none remain, say so. Distinguish missing evidence from a demonstrated defect.
