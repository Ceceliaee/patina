# Classification

## Decide what belongs together

Read `patina classify categories --json` for the catalog. To review assignments, run `patina classify list --json` with the scope below. Match `data.profile` across replies and pages. Stop and reload the intended profile if it changes. For a list-only request, return the requested rows and stop.

- Default to unclassified items (`from` is `other`). For one type, add `--kind app` or `--kind website`. Use `--scope all` to review all apps and sites, revisit specific existing assignments or verify a save. State which scope you reviewed. Only propose changes within the user's request.
- Follow the user's instructions first, then their existing categories and naming conventions. Use comparable assignments in the reviewed scope as evidence. If the user groups editors by project, keep that convention. Reuse an existing category when it fits.
- Suggest a new category only when requested or when a distinct use has no good match. Match the user's language and level of detail. Avoid near-duplicates and respect requests to keep the existing set.
- Judge apps and sites separately using their visible names and identifiers. A browser can serve many purposes. Avoid inferring its role from one site or assigning its category to every site. Leave ambiguous items unchanged and explain what would resolve them. Avoid reading titles to guess intent.
- Preserve existing choices unless the user asked to revisit them. Omit unchanged rows. If nothing can be assigned, explain why and stop before preview.

## Preview the exact changes

Use the profile and each object's `id`, `from` and `revision` from the classification list. Never construct IDs from activity results or names. Each change takes either `to` with an existing category ID or `create` with a new label. Keep reasons out of the JSON.

```json
{
  "profile": "PROFILE",
  "changes": [
    {"id": "app:editor.exe", "from": "other", "revision": "REV", "to": "development"}
  ]
}
```

Use one spelling per new label, trimmed and free of control characters, at most 80 UTF-16 code units. Avoid case-insensitive collisions. Include each object once. Split more than 1,000 changes into batches. Serialize UTF-8 JSON to stdin or a private temporary file passed with `--file`. Never interpolate returned strings into shell code.

Run `patina classify preview --json` for each batch. Inspect `data.items` and `data.new_categories`. Separate conflicts and already matching items, then preview any revised input again. Retain each reviewed input and its `data.preview` digest.

In chat, summarize the scope and counts, then show every proposed item with its current and proposed categories. Group by destination when useful. Distinguish duplicate names by identifier. Mark new categories, give reasons for non-obvious moves and explain unresolved cases. Explain that history is regrouped while app time stays the same. A website replaces the browser category only during linked intervals.

## Honor the decision in chat

- **Preview only or no decision** — Stop after showing the plan. Discard cancelled plans.
- **Revise without saving** — Change only the requested assignments, preview again and show the updated plan. Wait for approval.
- **Save** — Apply only what the user approved. For “move the editor to Study and save the rest as shown”, update just that row in the reviewed plan. For “save only the editor”, exclude every other row. No second confirmation in Patina.

The digest checks the input only. Before applying, run preview on the approved input and compare the actual items with the decision. Use the digest from this preview. If a reviewed assignment changed, the profile differs, a name or target changed unexpectedly, or a conflict appeared, show the differences and wait for a new decision. Never silently add newly discovered items or overwrite intervening manual edits.

## Save and verify

Pass the same reviewed JSON to `patina classify apply --preview DIGEST --json` with the matching digest for each approved batch. Inspect every reply.

- `pending` is a preview. Report `applied`, `already` and conflicts (`missing`, `changed`, `category_conflict`) separately. Exit 5 can include successful writes. If `data` is null, reload the context before proposing a correction.
- Verify saved assignments on the same profile using `patina classify list --scope all --json` and the category list. Match each reviewed ID's current `from` to the previewed `to`, including generated IDs for new categories. Recheck the same historical range if relevant.
- On exit 6 or a lost reply, reconcile first. Never replay a whole batch blindly or use old approval for a new proposal. State which results remain uncertain.

Remove temporary plan files you created when the review ends.
