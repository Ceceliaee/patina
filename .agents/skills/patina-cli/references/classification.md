# Classification

## Review the right objects

Read `patina classify categories --json` and `patina classify list --json`. Match `data.profile` on the catalog and every list page. Restart if it changes. Review unclassified rows by default. Use `--kind app` or `--kind website` for a single type, and `--scope all` for existing assignments or verification. State the scope. Stop after a list-only request.

Follow the user's grouping and naming conventions. Reuse suitable categories. Propose a new one only when requested or when no existing one fits and the user allows it. Judge apps and sites independently. A browser can serve many purposes. Explain uncertainty and leave ambiguous rows unchanged. Avoid querying titles to infer intent. Skip unchanged rows and preserve prior choices outside the request.

## Preview and decide

Copy `profile`, `id`, `from` and `revision` from the classification results. Activity IDs and names cannot substitute. Use one change per object with either `to` (category ID) or `create` (new label). See `patina classify preview --help` for the [plan format](../../../../apps/patina-cli/src/commands.rs). Use one spelling per label, trimmed, free of control characters and within 80 UTF-16 code units. Check for case-insensitive duplicates. Split batches above 1,000 objects.

Process dependent batches in order. If two previews use `create` for the same new label, saving the first changes `new_categories` in the second even with the same digest. Its old receipt will fail verification. Keep confirmed writes, reload the catalog and rows, and preview only the remainder with fresh revisions and the verified ID in `to`. Show the new result and resolve any changed decision before saving. Never bypass verification or replay earlier batches.

Send UTF-8 JSON via stdin (omit `--file` or use `--file -`) or a private file via `--file PATH`. Keep reasons outside the JSON. Run `patina classify preview --json`. Separate conflicts and already-matching items and preview revised input again. Retain the exact input, raw successful response and digest for each displayed batch.

Show each item's current and proposed category, disambiguate duplicate names by ID, identify new categories and unresolved cases, and explain non-obvious choices. History is regrouped without changing app time. A website overrides its browser category only for linked intervals.

Stop on review-only requests or missing approval. Discard cancelled plans. A revision without permission to save needs a new decision. If the user explicitly approves only a subset or specifies an exact edit and save, preview that precise scope and check each result against the approved decision. Ask again only if a material choice is still unresolved or something differs unexpectedly.

## Apply once and reconcile

Recheck the profile and relevant catalog labels, including source names. The [digest](../../../../crates/activity/src/recording/classification/batch.rs) covers the input alone. On any discrepancy, missing data, conflict or failed check, stop for fresh review. Never downgrade a failed check.

If `patina classify preview --help` lists `--reviewed`, keep the approved batch’s original successful stdout in a private UTF-8 file, without reserializing it. Repeat the exact input with `patina classify preview --reviewed SHOWN.json --json`. This [read-only check](../../../../apps/patina-cli/src/review.rs) compares the new result with the saved reply. Keep the two outputs separate.

Only on older clients without that option, preview the same input again. Require identical successful protocol 1 replies, the same valid digest, every expected ID once, only pending changes, zero conflicts, and matching names, assignments, targets and new categories.

After approval and successful verification, submit exactly that input with `patina classify apply --preview DIGEST --json` using the fresh `data.preview`. Verify each ID's current `from` against the reviewed `to` and its label on the same profile using all pages of `patina classify list --scope all --json` and `patina classify categories --json`. Include generated category IDs.

- `pending` is only a preview. Separate `applied`, `already` and conflicts (`missing`, `changed`, `category_conflict`). Exit 5 can include writes. Preserve partial data. If absent, inspect current state before proposing corrections.
- Exit 6 or a lost reply leaves the outcome unknown. Reconcile without replaying the batch. Report remaining uncertainty and obtain a decision for any new proposal.

Remove only temporary plan and preview files created for this review when it ends.
