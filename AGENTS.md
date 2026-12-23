# Patina

## Feature work and fixes

For feature design, implementation, refactors and bug fixes, use the relevant checks without waiting for a review request. Trace the action to its [owner and failure paths](.agents/skills/patina-code-review/SKILL.md#feature-work-and-fixes), check [reuse](.agents/skills/patina-find-simplifications/SKILL.md#feature-work-and-fixes) before adding a second path, and choose [regression evidence](.agents/skills/patina-pre-push-checks/SKILL.md#feature-work-and-fixes) before editing.

For repeated work, I/O or long-lived resources, check [cost and cleanup](.agents/skills/patina-code-review/references/risk-review-map.md#performance-and-cleanup). For desktop interactions use [Quiet Pro](.agents/skills/patina-quiet-pro-review/SKILL.md).

Keep proposals read-only. During implementation fix issues on the affected path and verify the result. Respect narrower requests and leave unrelated cleanup out.

<a id="documentation-hygiene"></a>

Apply [documentation hygiene](.agents/skills/patina-doc-hygiene/SKILL.md#feature-work-and-fixes) to features and fixes. Follow the [affected guidance](docs/documentation.md#知识的归属) through the reader’s entry points. Keep correct guarantees when fixing regressions. Use the [handoff and archive rules](docs/documentation.md#工作记录与归档) for execution records.

## Task Scope and Continuation

Questions, reviews and plans authorize inspection and the requested answer or document. Preserve unrelated edits. Pause only the affected action if ownership, consent or irreversible data loss is unclear. A new visual direction needs user approval. Stop before full review if external PR intake fails.

On machines with a Trojan/ShellLoader.gx quarantine, skip previously blocked targets and commands that include them, including `cargo xtask`, `cargo test-headless`, updater library tests and `manual_review`. Report missing evidence.

## Public Identity

Use `Ceceliaee` for public attribution. Keep personal identifiers, real activity and credentials private. Inspect external helpers before execution.

## GitHub Push and Issue Rules

Create branches or PRs only on request. A push requires a destination and scope requested for this task and consumes that permission. Force pushes, tags, releases, signing, store operations and Issue changes (including closing keywords) each need separate authorization. Never sign a listed Firefox release locally.
