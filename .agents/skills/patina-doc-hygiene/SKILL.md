---
name: patina-doc-hygiene
description: Check affected guidance alongside Patina feature design, implementation, refactors and bug fixes even when docs go unmentioned. Review documentation governance, guides, plans and archives. Excludes prose-only edits and product translation.
---

# Documentation ownership and lifecycle

Apply all three [governance sources](references/governance-sources.md) by default. Use DSH to trace each reader's path to one owner, GPT to keep only necessary decisions in the entry point, and @poteto to check which mistakes a test prevents and which still need an explanation. For a system-wide review or model change, open the reference and compare upstream guidance before recommending policy changes.

## Feature work and fixes

Use this alongside the feature's own workflow. Trace the affected decision through the [owner map](../../../docs/documentation.md#知识的归属), implementation and actual reader entry points. For a design or review, flag consequences for those readers without presenting proposals as shipped. Keep reviews read-only and future plan items unchecked.

When implementing, update affected guidance in the same task unless the user limits the scope. Check for stale or duplicated instructions even if nobody mentioned docs. Revise the existing passage, consolidate overlapping explanations and link to the owner. Keep architecture focused on responsibilities, data flow and invariants. See [the plugin example](references/diataxis-routing.md#feature-changes-across-guides) when several guides overlap.

If a fix restores a documented guarantee, keep that guarantee and test the regression. Leave accurate, useful text alone. Check affected language versions and links, preserve exceptions and recovery, and keep unrelated cleanup out of the change.

## Guides and records

- **Guides.** Identify what readers should accomplish or decide. For mixed audiences or a new structure, use [reader-purpose routing](references/diataxis-routing.md). A how-to needs prerequisites, observable success and a recovery path. Keep exact contracts in one place.
- **Plans.** Record evidence and open work in `docs/working/` when needed. Adapt the [plan template](templates/working-execution-plan.md) to the task.
- **Archives.** Verify completed actions, explain rejections and name the recipient and trigger of each transfer. Leave unowned work open. Check durable outcomes in active owners before moving a completed plan to `docs/archive/`. Use the `web-sync/` subdirectory in both locations for extension records.

Check [local restrictions](../../../docs/quality.md#验证范围) before choosing validation. For changed commands, behavior, anchors or paths, follow [operational checks](references/operational-fact-checking.md). After a move, verify inbound references and the [archive comparison](../../../docs/documentation.md#验证文档) as well as current links.

Check the affected section, UTF-8 and Markdown structure. After a move or heading change, report current links and new archive failures against the named baseline separately. Identify any missing evidence. Continue independent corrections if a claim needs a decision or unavailable runtime evidence.
