# Reader-purpose routing

Choose the repository owner and lifetime first. Within that owner, shape each section around the reader’s immediate job. Plans, archives and generated outputs can keep their existing form.

| Reader needs to | Form | Patina example | What to verify |
| --- | --- | --- | --- |
| Learn by doing | Tutorial | First local startup for a contributor | A safe starting state, bounded steps, recognizable milestones and a successful finish |
| Complete a known task | How-to | Rotate a signing key | Assumptions, authorized steps, verification, stop conditions and rollback readiness |
| Look up exact facts | Reference | Backup fields and allowed values | Searchable headings, consistent names, complete constraints within scope, links to the schema |
| Understand a decision | Explanation | Why backups use a local-first design | Relevant trade-offs and consequences, linked to the authoritative format and procedures |

A “getting started” page can serve returning maintainers as a how-to. Decide from the outcome they need. A request to document a procedure confers no permission to carry it out.

Keep short prerequisites, verification notes or essential rationale beside the step they qualify. If the reader needs to look up a field independently of the design discussion, put the contract in its owner and link to a separate explanation or clearly marked section. Existing contributor entry points can serve several jobs through distinct sections. Split files only when readers benefit.

Resolve the structure from the task and current owners. Ask about audience only when an unresolved choice would materially change the result.

## Feature changes across guides

Start with the decision that changed. Search for its existing wording, command, UI label or setting across affected paths. Read the surrounding section before adding text. Replace obsolete statements in place. If several paragraphs explain the same rule, keep the full rule with its owner and leave a short consequence or link where others need it.

For example, when plugin updates change, follow only the affected paths.

| Reader's question | Where to look or edit |
| --- | --- |
| Which component verifies a package and what invalidates consent? | [Architecture](../../../../docs/architecture.md#安装与授权) owns the trust boundary. Link out for button sequences and publishing steps. |
| What appears on first install, on update or when permissions are unchanged? | Check the actual dialog and both market guides, [English](../../../../plugins/README.md#installation-and-management) and [Chinese](../../../../plugins/README.zh-CN.md#安装与管理). |
| What leaves the device or survives an update? | [Product commitments](../../../../docs/product.md#记录与数据去向) and [plugin behavior](../../../../docs/product.md#插件与提醒) cover the user consequences. |
| How do maintainers publish and verify the package? | Keep the sequence in [plugin release](../../../../docs/release.md#官方插件独立发布). Preserve the client trust decision in architecture. |

A change to the confirmation dialog can require both market guides without changing the signature protocol or publishing process. A fix restoring the documented refresh interval can need just a boundary test. Check each actual entry point before concluding that a document needs editing. Avoid adding a chronological feature log to a long-lived guide.
