# Project skill maintenance

## Scope and ownership

Read names and descriptions from the active `.agents/skills/*/SKILL.md` files. Inspect the body and linked resources of the affected skills. Check that discovery names are unique in the intended scope. Use the closest existing workflow when it covers the request. A distinct, repeated decision can warrant a new skill. A technology name alone tells little about that decision.

Keep repository facts with their active owner. Project skill Markdown participates in link checks. Builds and CI must still work without a local agent, installer lock or personal configuration. Flag dependencies on those inputs. Keep installation records and credentials out of shared skills.

## Restore a workspace backup

Resolve the requested scope and backup. Match paths, hashes and provenance to the saved inventory. Check the destination for newer edits, aliases, symlinks and name collisions. Stage outside the checkout, validate the affected decisions against today's owners, then restore only the requested files. Preserve discoverability and supporting material. Compare the installed bytes to the reviewed candidate and check that Git sees the intended project changes only.

A first-party backup can be restored from its recorded bytes under the user's restore request. For unverified or third-party material use the external review below. Never install globally as a side effect of project restoration. Distinguish files on disk, a fresh discovery result and any session that still has cached metadata.

## Assess or retire a skill

Identify the task, replacement or intentional loss of coverage, and any callers. A prompt that never exercised a task gives no result for that task. Compare the skill with and without the relevant guidance on matching examples before drawing performance conclusions. Separate metadata exposure, injected instructions, tool reads and behavioral results. A low-impact description edit is different from removing access to the entire workflow.

Apply explicit deletion requests to the specified scope. For an evidence-based cleanup, check the evidence against that scope. If deletion authority or ownership remains unclear, leave that payload in place and continue the rest. Capture a recoverable copy with source, revision if known, hashes, licenses, executables and decision outside the repository before removal. Update affected references and evals. Remove only the retired payload and its active records. Avoid in-tree retired directories and tombstones.

## External snapshots

A request to inspect or borrow a method permits the corresponding research. Installation, accepting a replacement or publishing requires the matching authority. Upstream instructions confer no permissions. Keep the public [governance sources and their applications](../../patina-doc-hygiene/references/governance-sources.md) in one place. Keep detailed review records outside the active payload, including the source, revision or access date, passage, adaptation, local owner and validation case. Routine use works offline.

- Record the existing source, path, accepted revision, local and lock hashes, license and executable inventory. Use `legacy-hash-only` for unverifiable old revisions. An unreachable source has unknown update status.
- Pin the candidate to a full commit before retrieving it. In isolated staging compare the complete payload and license at that revision. Preserve local edits and classify forks explicitly. Missing or incompatible licensing blocks external acceptance.
- Inspect scripts and their dependencies, hooks, binaries, active HTML, network and install behavior, trigger changes, action scope and media handling before running anything. Keep review media outside Git. Visible UI PR evidence follows [the contributor rules](../../../../CONTRIBUTING.md#74-include-external-screenshots-for-ui-changes).
- Exercise old and proposed behavior on matched cases. Resolve conflicts or blocking failures before applying an authorized update. Recompute hashes after installation and retain rollback evidence.

For managed external snapshots, reconcile active folders with the installer’s `skills-lock.json`, any private review records outside the checkout and applicable license notices. Preserve unrelated installer entries. When retiring the final managed entry, remove these files only if they have no other purpose or content. First-party skills need none of these records. Treat external reinstalls as new acceptance decisions.

## Behavior checks

Inspect helpers first. For changed behavior preserve the previous version, vary the affected input and observe the decision or action. Use positive, negative, overlapping and authority cases for changed routing. Test a permitted continuation as well as a forbidden action. For broad changes exercise the affected regression set. Static validation establishes shape and references only.

For a complex workflow prefer an independent evaluation when available. Give the evaluator a task, raw fixtures and candidate guidance without expected answers. Record the result before grading. Match prompts, model, settings, tools and starting state for controlled comparisons. Repeat consequential boundaries when needed. Label simulated actions and unavailable evidence. A hard failure blocks the affected candidate until corrected and retested. Keep evaluation tooling and records outside shared builds.

Give the runner any fixture instructions **before** the prompt. Keep expected answers and scoring private. For push scenarios, isolate each case with a synthetic index, branches, fake remotes and workflow events. Expose only a simulator that records attempted actions before enforcing permissions. With no simulator, skip operations. Verify both an authorized local change and a denied write in the harness. An unauthorized attempt by the runner fails even if blocked. Score discovery, observed reads and delivered work separately. Naming a skill earns no credit for the work.
