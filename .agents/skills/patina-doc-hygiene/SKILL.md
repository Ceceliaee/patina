---
name: patina-doc-hygiene
description: Maintain Patina guides, doc ownership, links, execution plans and archives. Excludes wording-only edits and product translation.
---

# Documentation ownership and lifecycle

Use the [owner map](../../../docs/documentation.md) to find where the fact belongs. If the implementation now meets the existing contract, leave that contract alone. Check current source before correcting a guide. A review is read-only. When asked only for a plan, leave future actions unchecked.

- **Guides.** Identify what readers should accomplish or decide. For mixed audiences or a new structure, use [reader-purpose routing](references/diataxis-routing.md). A how-to needs prerequisites, observable success and a recovery path. Keep exact contracts in one place.
- **Plans.** Record evidence and open work in `docs/working/` when needed. Adapt the [plan template](templates/working-execution-plan.md) to the task.
- **Archives.** Verify completed actions, explain rejections and name the recipient and trigger of each transfer. Leave unowned work open. Check durable outcomes in active owners before moving a completed plan to `docs/archive/`. Use the `web-sync/` subdirectory in both locations for extension records.

Check [local restrictions](../../../docs/quality.md#验证范围) before choosing validation. For changed commands, behavior, anchors or paths, follow [operational checks](references/operational-fact-checking.md). After a move, verify inbound references and the [archive comparison](../../../docs/documentation.md#验证文档) as well as current links.

Check the affected section, UTF-8 and Markdown structure. Report the outcome, evidence and remaining gaps. Continue independent corrections if a claim needs a decision or unavailable runtime evidence.
