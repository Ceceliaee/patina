---
name: patina-skill-governance
description: Audit, edit, restore or retire Patina project skills. Review triggers, model upgrades and upstream guidance for skills. Excludes project docs, ordinary code review and CLI usage.
---

# Maintain Patina project skills

Apply all three [governance sources](../patina-doc-hygiene/references/governance-sources.md) by default. Use DSH to keep facts with their owners, GPT to narrow triggers and defer optional detail, and @poteto to compare behavior with and without a disputed instruction. For a governance review, model change or upstream refresh, open the reference and compare all three sources. Include realistic prompts that name none of them.

Work in the requested scope. Check the actual skill directories, their discovery metadata and Git visibility. Project skills under `.agents/skills/` belong in Git. Keep personal installer state under the [ignore rules](../../../.gitignore). Follow [project permissions](../../../AGENTS.md) and [documentation checks](../../../tools/xtask/src/docs.rs). The published [CLI skill](../../../skills/patina-cli/SKILL.md) has a separate distribution contract even when names match.

An audit reports findings. A requested local correction or restore includes the necessary validation. Protect unrelated edits. A group result or an unopened file alone cannot justify retiring a skill. Check its own task and the requested deletion scope first.

For ordinary edits, verify the specific source, command or policy that changed. Keep the description discriminating and put conditional detail behind links. Preserve distinct tasks, examples and regression cases. Check UTF-8, discovery, links, eval definitions and Git visibility. Test changed decisions using realistic requests, including neighboring tasks and permission boundaries.

When reviewing triggers, try a feature proposal, a behavior change and a regression fix that name no skills or quality concerns. Verify the [development checks](../../../AGENTS.md#feature-work-and-fixes) influence placement, reuse, resource lifetime and regression coverage only where relevant. Check that [documentation hygiene](../patina-doc-hygiene/SKILL.md#feature-work-and-fixes) preserves design-only scope and updates only affected guidance. A correct no-edit decision can still require checking the contract.

Use the [maintenance reference](references/governance.md) for restoration, retirement, external sources and behavioral evaluation. Report what changed, what was actually exercised and what remains uncertain. Store rollback evidence and trials outside the project.
