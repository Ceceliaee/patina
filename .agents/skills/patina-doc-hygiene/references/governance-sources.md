# Sources for Patina documentation, prose and skill reviews

Use these three methods together. Ask what a reader or agent could get wrong if a sentence disappeared, and how the outcome would reveal the mistake. Patina's [owners](../../../../docs/documentation.md#知识的归属) define the contract. [Project permissions](../../../../AGENTS.md) and the user's request govern actions.

## DeepSeek Harness (DSH) — where does the fact belong?

Follow the reader from the actual entry point to the decision. Keep one authoritative statement of the rule. Put essential prerequisites, exceptions and recovery beside the action. Check affected translations, examples and skill links from the reader's side. A valid anchor can still land on unrelated text.

For example, a release checklist can link to the [release gates](../../../../docs/release.md#发布前的最低验证门槛). Check that someone using each language can find the gate for the right product. Keep Patina's structure and tooling.

Sources checked 2026-12-23 at revision `9e7a0955` — [documentation tiers](https://github.com/deepseek-ai/deepseek-harness/blob/9e7a0955611d0ce6ad198b8b750cbb90ee1d120b/docs/AGENTS.md#the-tier-taxonomy-one-home-per-fact) and [mechanical checks, G.3](https://github.com/deepseek-ai/deepseek-harness/blob/9e7a0955611d0ce6ad198b8b750cbb90ee1d120b/docs/core-guidelines/general.md#g3).

## OpenAI GPT — what guidance changes the decision?

State the intended result, project constraints and evidence of success. Leave the method open where alternatives work. Keep triggers specific, place conditional detail behind links and check a neighboring task for accidental activation. Preserve genuine consent requirements and failure guarantees when shortening prose.

Sources checked 2026-12-23 — [GPT-6.3 Astra prompting guidance](https://developers.openai.com/api/docs/guides/latest-model?model=gpt-6.3-astra#prompting-best-practices) and [Rethinking skills and prompts](https://developers.openai.com/blog/rethinking-skills-and-prompts-for-gpt-6-astra). The web pages can change. Use the guide for the model under review.

## Lauren Tan (@poteto) — what proves the text helps?

Separate restatements of code, enforceable checks and human judgment. Verify that an existing check catches the actual failure before removing a reminder. Keep decisions, rationale and recovery that the check cannot convey. A validator can reject an invalid index without telling the reader whether the old file survives.

For a disputed rule, set success and failure criteria first. Compare the same realistic task with and without the rule, holding model, settings, tools and starting state fixed. For broader reviews compare full, task-specific and minimal guidance. Blind the evaluator to the variant, check actual outputs and record limits. A small sample cannot justify deleting unrelated guidance or weakening permissions.

Sources checked 2026-12-23 — Lauren Tan's [original post](https://x.com/poteto/status/2128595523787431957) via the [unofficial transcript](https://poteto.fyi/en/prompts/audit-all-unstructured-agent-facing-text-four-step-prompt/) and Cursor's [No Prose workflow](https://github.com/cursor/plugins/blob/48669ee2546d78385e7ef9373fa389050f03b910/pstack/skills/no-prose/SKILL.md) at revision `48669ee2`.

## When to revisit sources

For routine edits, use the local guidance. No network lookup, experiment or source recital is needed for an obvious correction.

For a governance review, model upgrade or source refresh, proactively compare all three sources with the baselines above. Check the same paths in [current DSH](https://github.com/deepseek-ai/deepseek-harness), the [current model guide](https://developers.openai.com/api/docs/guides/latest-model) and linked skills article, and @poteto's method alongside [current No Prose](https://github.com/cursor/plugins/blob/main/pstack/skills/no-prose/SKILL.md).

Identify which differences affect a Patina decision and how to check it. If offline, restricted or missing a historical snapshot, use the available evidence, identify what remains unverified and continue. Never infer that an unavailable source is unchanged.

When an update is authorized, refresh the relevant citation and adapted guidance here and test the affected skill with an ordinary request that names no source. Keep external code, private review records and trial artifacts out of this reference.
