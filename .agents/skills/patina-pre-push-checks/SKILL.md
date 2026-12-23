---
name: patina-pre-push-checks
description: Plan regression checks during Patina feature design and select targeted validation for implementations, refactors and bug fixes. Also check diffs, commits, push readiness, grouped pushes and release candidates. Excludes review-only requests.
---

# Validate the affected behavior

Separate the requested action from the checks. [Repository permissions](../../../AGENTS.md) and current user instructions control writes. Readiness alone, even with “continue”, authorizes no commit or push.

## Feature work and fixes

Before editing, identify one observable success and the failure most likely to escape it. For design-only requests, include the check in the proposal without running it. For a fix, use the [original failing input or a discriminating control](../../../docs/quality.md#修复与回归证据) where risk warrants it. Exercise the same entry after the change. Prefer an existing focused check if it catches the defect. Add a regression case when protection is missing.

During implementation, run the smallest [locally allowed checks](../../../docs/quality.md#验证范围) that cover the affected callers and failure paths. Recheck affected consumers when shared behavior changes. Confirm the intended cases ran and report gaps, including anything blocked locally. Avoid unrelated suites and resource runs. Ordinary development needs no upstream, staging, commit or push.

## Diff and delivery checks

Inspect status, staged and unstaged changes, untracked files and existing commits. Keep unrelated work separate.

- For a local commit, check the index against `HEAD` or the initial empty tree. Follow [staged checks and split rules](../../../CONTRIBUTING.md#43-write-clear-commits) for each group. New files and Markdown still count toward the file limit. Estimate proposed groups without staging for a read-only question. No upstream is needed.
- For outgoing changes, resolve the named target, configured upstream or verified PR base and record the merge base. If unresolved, continue independent checks and withhold the outgoing verdict.
- For an actual “全部推到仓库” or “全部推送到仓库” request, start the user's [grouped push procedure](references/validation-map.md#grouped-push) before committing. A quoted phrase or “只检查” grants no write access.

Apply [machine exclusions and validation scope](../../../docs/quality.md#验证范围) first. Test affected consumers and failure paths. For mixed changes, release preparation or prior results, use the [evidence guide](references/validation-map.md). Check for unexpected generated changes. Report what passed on the final candidate, what is missing and which decision that affects.
