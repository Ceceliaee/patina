---
name: patina-prose-standard
description: Write or review Patina engineering prose, style guidance, comments, diagnostics and release notes. Tighten affected explanations during feature work and fixes. Excludes product translation and lifecycle-only work.
---

# Precise engineering prose

Apply all three [governance sources](../patina-doc-hygiene/references/governance-sources.md) by default. Use DSH to put the explanation where the reader decides, GPT to remove needless prescriptions, and @poteto to test each cut against a concrete misunderstanding or failure. For a review of the writing standard or a model change, open the reference and compare upstream guidance. For a small edit, apply these principles locally and respect the requested output.

Read the passage in context. Under [engineering prose guidance](../../../docs/quality.md#工程表述), preserve who must do what, under which conditions, in what order and with which exceptions or failure consequences. Keep commands, measured bounds, provenance, suppression reasons and resolvable follow-ups that carry meaning.

When a feature or fix changes an explanation, read the surrounding section and revise it in place. Use [reader guidance](../patina-doc-hygiene/references/diataxis-routing.md#feature-changes-across-guides) to consolidate repeated procedures. Keep the invariant or rationale that still affects decisions. Cut repetition, control-flow narration and review history. Restore verified caller-visible behavior missing from an API comment even if the result is longer. See [examples](references/examples.md) for disputed cuts, public claims or release wording.

Check public claims against actual behavior, especially data movement. Use [safe attribution and examples](../../../AGENTS.md#public-identity). Follow the relevant [desktop](../../../docs/release.md) or [Web Sync](../../../extensions/web-sync/docs/release.md) release policy. Route product translations to [desktop and plugin localization](../../../docs/localization.md) or [Web Sync copy review](../../../extensions/web-sync/docs/development.md#界面与本地化) for the affected product. For moves or ownership changes, apply [documentation governance](../../../docs/documentation.md) before polishing.

Review-only work returns findings or proposed wording. When editing, keep unresolved obligations intact and finish independent changes. Recheck meaning, UTF-8, headings, links and code fences. Use [validation for the changed surface](../../../docs/quality.md#验证范围) and flag any unresolved meaning or missing evidence.
