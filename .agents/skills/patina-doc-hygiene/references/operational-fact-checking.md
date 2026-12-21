# Operational fact checking

## Claims readers act on

Check changed or newly relied-on claims. Trace a default, field, failure, support boundary or generated output to its current implementation, schema, generator or test. Archived prose can help locate the owner. Correct the owning source first when authorized.

For example, check command aliases in [Cargo configuration](../../../../.cargo/config.toml), subcommands and platform gates in [xtask](../../../../tools/xtask/src/main.rs), and browser extension scripts in the [extension manifest](../../../../extensions/web-sync/package.json). Verify working directory, arguments and supported environment. Avoid reconstructing commands from old plans.

Use existing evidence when it covers the same inputs. Run a changed invocation in its documented form only where safe, permitted and compatible with [machine restrictions](../../../../docs/quality.md#验证范围). Record the observed result. A parser can establish accepted flags but cannot show that the desktop launched. Do not use credentials, publish or change live data to prove wording.

For a procedure, check the starting state, visible finish, likely failure, safe recovery and next reference. If evidence is missing, narrow or remove unsupported claims, identify the remaining check and responsible owner, and complete independent work.

## Moves and renamed headings

Check current links and incoming references to old paths and anchors. Include plain text, scripts and known cross-repository callers. Rebase relative links in the moved file and verify the new fragments.

For archive evidence, inspect the [actual Verify step](../../../../.github/workflows/verify.yml) for the exact candidate and its comparison base. A push compares against the previous tip, a PR against the merge base. An initial push checks all archives. With no explicit base the local archive comparison uses HEAD, which may already contain the move.

If the checker cannot run, compare affected links with the pre-change tree. Check the [baseline logic](../../../../tools/xtask/src/docs/baseline.rs) for repeated occurrences and targets that used to resolve. Report the compared scope. A passing fixture test or current-docs check alone cannot establish a clean archive delta.
