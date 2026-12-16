---
name: patina-pre-push-checks
description: Select or run Patina checks for a diff, commit, push readiness, grouped push or release candidate. Exclude review-only requests.
---

# Validate the actual candidate

Separate the requested action from the checks. [Repository permissions](../../../AGENTS.md) and current user instructions control writes. Readiness alone, even with “continue”, authorizes no commit or push.

Inspect status, staged and unstaged changes, untracked files and existing commits. Keep unrelated work separate.

- For a local commit, check the index against `HEAD` or the initial empty tree. Follow [staged checks and split rules](../../../CONTRIBUTING.md#43-write-clear-commits) for each group. New files and Markdown still count toward the file limit. Estimate proposed groups without staging for a read-only question. No upstream is needed.
- For outgoing changes, resolve the named target, configured upstream or verified PR base and record the merge base. If unresolved, continue independent checks and withhold the outgoing verdict.
- For an actual “全部推到仓库” or “全部推送到仓库” request, start the user's [grouped push procedure](references/validation-map.md#grouped-push) before committing. A quoted phrase or “只检查” grants no write access.

Apply [machine exclusions and validation scope](../../../docs/quality.md#验证范围) first. Test affected consumers and failure paths. For mixed changes, release preparation or prior results, use the [evidence guide](references/validation-map.md). Check for unexpected generated changes. Report what passed on the final candidate, what is missing and which decision that affects.
