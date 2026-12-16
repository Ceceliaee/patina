---
name: patina-find-simplifications
description: Find safe reductions in a bounded Patina feature, module or diff. Implement only when requested. Excludes defect reviews and redesign.
---

# Patina simplification

For an audit, inspect and recommend without editing. Stay within the named area. Start with the requested candidate or a recurring cost such as duplicated state, multiple writers or forwarding layers.

Identify what would disappear, who [owns the behavior](../../../docs/architecture.md#代码落点) and which callers still need it. Check production, generated, dynamic and supported external uses. Tests and old design notes can expose an obligation, but their existence alone cannot settle it.

Use the [candidate rubric](references/candidate-rubric.md) for uncertain consumers, compatibility, trust boundaries, stateful merges or dependency swaps. Withhold an unsafe candidate and continue evaluating independent ones. Removing a feature or supported behavior needs a separate decision.

Recommend only a concrete reduction with preserved behavior, a tradeoff and an observable way to verify it. Report unrelated bugs separately. Zero qualifying candidates is a valid result.

When implementation is requested, remove superseded paths and their dedicated machinery. Follow [risk-matched validation](../../../docs/quality.md#验证范围) through the surviving caller. Check the final diff for hidden replacements. Separate production costs, tests and prose. If production grows, identify the states, interfaces or dependencies actually retired. Withdraw the claim if no gain survives.
