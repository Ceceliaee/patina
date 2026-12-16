---
name: patina-quiet-pro-review
description: Design, implement or review Patina desktop UI, GPUI interaction, responsiveness and accessibility. Excludes browser extension UI.
---

# Quiet Pro desktop UI

Match the requested mode. Keep reviews read-only. For a general correctness review, use this guidance only for the visible contract. A new visual direction needs an [explicit decision](../../../docs/ui.md#界面审查). Existing approved interaction fixes can proceed.

Inspect actual consumers against [component ownership](../../../docs/ui.md#共享组件的归属). Reuse controls when behavior matches. Keep feature state and one-off combinations in their feature. Share a new interaction when independent consumers change together or it defines a stable global primitive.

For states, overlays, focus, layout or slow page switches, use the [interaction guide](references/interaction-review.md). Identify the affected user action, expected state and assertion that detects a regression. Check [local restrictions](../../../docs/quality.md#验证范围) before selecting cases. Distinguish observed behavior from gaps requiring a native session.

Visible UI PRs need [external screenshot evidence](../../../CONTRIBUTING.md#74-include-external-screenshots-for-ui-changes) alongside repeatable checks. Keep review media out of the repository. Uploading it needs its own authorization.
