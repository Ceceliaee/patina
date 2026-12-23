# Classification

## Select the scope

Read `patina classify categories --json` for category IDs and labels. Use `patina classify list --json` for unclassified objects (`from` is `other`). Add `--kind app` or `--kind website` for one type. Use `--scope all` for existing assignments or verification. Match `data.profile` on the catalog and every list page. Reload the intended profile if it changes. Stop after a list-only request.

Follow the user's grouping and naming conventions. Reuse suitable categories. Suggest a new one only when requested or when a distinct use has no good match and the user allows additions. Judge apps and sites independently. One site rarely describes a whole browser. Leave ambiguous items unchanged and explain why. Avoid reading titles to guess intent. Omit unchanged rows and preserve choices outside the request.

## Preview the exact plan

Copy `profile` and each object's `id`, `from` and `revision` from the classification list. Never substitute activity IDs or display names. Use either `to` for an existing category ID or `create` for a new label. For example, replace these illustrative values with the actual results.

```json
{
  "profile": "PROFILE",
  "changes": [
    {"id": "app:editor.exe", "from": "other", "revision": "REV", "to": "development"}
  ]
}
```

Use one spelling per new label, trimmed and free of control characters, up to 80 UTF-16 code units. Avoid case-insensitive collisions. Include each ID once and split batches above 1,000 changes. Keep reasons outside the JSON.

Process dependent batches in order. If two previews use `create` for the same new label, saving the first changes `new_categories` in the second even with the same digest. Its old receipt will fail verification. Keep confirmed writes, reload the catalog and rows, and preview only the remainder with fresh revisions and the verified ID in `to`. Show the new result and resolve any changed decision before saving. Never bypass verification or replay earlier batches.

Run `patina classify preview --json` with UTF-8 JSON on stdin. Omitting `--file` and passing `--file -` both select stdin. If the shell may change the encoding, use a private UTF-8 file via `--file PATH`. Separate conflicts and already-matching rows. Preview any revised input again. Retain each batch's exact input, original successful stdout and relevant catalog labels.

Show the scope, counts and every proposed change in chat. Give the current and target categories, IDs for ambiguous names, new labels, reasons for non-obvious moves and unresolved cases. Explain that history is regrouped while app time stays the same. Sites replace the browser category only for linked intervals.

## Respect the decision

Stop after preview unless the user explicitly approves saving. Discard cancelled plans. For a revision without save permission, preview and show the revised plan.

For “save only the editor” or an exact edit with save permission, build just the approved scope. Preview it separately and compare it with the user's decision. Use that batch's own input and response for verification. A changed scope has its own digest. Ask again only for an unresolved choice or unexpected change.

## Verify and submit once

Immediately before saving, recheck the profile and relevant catalog labels, including source names. The digest covers only the input. Stop for fresh review on any discrepancy, conflict or failed check. Never bypass a failed check by switching methods.

- If `patina classify preview --help` lists `--reviewed`, keep the original successful stdout in a private UTF-8 file without reserializing it. Run `patina classify preview --reviewed SHOWN.json --json` on the exact approved input. This read-only check repeats the preview. Keep the original file separate from the new output.
- Only on clients without that option, repeat `patina classify preview --json` on the same input. Require two successful protocol 1 replies with identical raw output, a valid matching digest, zero conflicts, every expected ID exactly once, only `pending` rows, and matching names, source and target IDs, target labels and `new_categories`.

Only after approval and successful verification, use the fresh `data.preview` as `DIGEST` in `patina classify apply --preview DIGEST --json` with the same approved input. Keep the exit code and reply before running other commands.

- `pending` is only a preview. Report `applied`, `already` and conflicts (`missing`, `changed`, `category_conflict`) separately. Exit 5 can include writes. Preserve partial data even when `error` is present.
- After any attempt, including null data, exit 6 or a lost reply, reconcile on the same profile using all pages of `patina classify list --scope all --json` and `patina classify categories --json`. Match each ID's current `from` to the approved `to` and check its label, including generated category IDs. A lost reply leaves attribution uncertain. Never replay a batch automatically.

Remove only the temporary plan and preview files created for this review when it ends.
