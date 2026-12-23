---
name: patina-quiet-pro-review
description: Design, implement, fix or review Patina desktop UI and GPUI interactions. Check shared controls, accessibility, loading and resource cleanup on desktop changes even without a UI review request. Excludes browser extension UI.
---

# Quiet Pro desktop UI

Match the requested mode. Keep reviews read-only. For a general correctness review, use this guidance only for the visible contract. A new visual direction needs an [explicit decision](../../../docs/ui.md#界面审查). Existing approved interaction fixes can proceed.

Inspect actual consumers against [component ownership](../../../docs/ui.md#共享组件的归属). Reuse controls when behavior matches. Keep feature state and one-off combinations in their feature. Share a new interaction when independent consumers change together or it defines a stable global primitive.

For changed states, overlays, focus or layout, use the affected parts of the [interaction guide](references/interaction-review.md). When changing navigation, lists, icons or refresh, trace the action to usable content and through dismissal and re-entry. Check another affected consumer of a shared control. Identify an assertion that detects the regression. Check [local restrictions](../../../docs/quality.md#验证范围) before selecting cases. Distinguish observed behavior from gaps requiring a native session.

Visible UI PRs need [external screenshot evidence](../../../CONTRIBUTING.md#74-include-external-screenshots-for-ui-changes) alongside repeatable checks. Keep review media out of the repository. Uploading it needs its own authorization.
