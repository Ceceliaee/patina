---
name: patina-prose-standard
description: Write or review Patina engineering prose, comments, diagnostics and release notes. Excludes product translation and lifecycle-only work.
---

# Precise engineering prose

Read the passage in context. Under [engineering prose guidance](../../../docs/quality.md#工程表述), preserve who must do what, under which conditions, in what order and with which exceptions or failure consequences. Keep commands, measured bounds, provenance, suppression reasons and resolvable follow-ups that carry meaning.

Cut repetition, control-flow narration and review history. Keep the invariant or rationale that still affects decisions. Restore verified caller-visible behavior missing from an API comment even if the result is longer. See [examples](references/examples.md) for disputed cuts, public claims or release wording.

Check public claims against actual behavior, especially data movement. Use [safe attribution and examples](../../../AGENTS.md#public-identity). Follow the relevant [desktop](../../../docs/release.md) or [Web Sync](../../../extensions/web-sync/docs/release.md) release policy. Product copy follows [localization](../../../docs/localization.md). For moves or ownership changes, apply [documentation governance](../../../docs/documentation.md) before polishing.

Review-only work returns findings or proposed wording. When editing, keep unresolved obligations intact and finish independent changes. Recheck meaning, UTF-8, headings, links and code fences. Use [validation for the changed surface](../../../docs/quality.md#验证范围) and flag any unresolved meaning or missing evidence.
