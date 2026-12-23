# Usage analysis

## Match the question to the data

Choose the smallest view that answers the question.

| Question | Command |
| --- | --- |
| Where did my time go today? | `patina activity summary --range today --by app --json` |
| Which sites did I use most yesterday? | `patina activity summary --range yesterday --by website --limit 5 --json` |
| How did last week vary by day? | `patina activity summary --range last-week --by category --interval day --json` |
| How much did I use a particular app last month? | `patina activity search --range last-month --by app --query TEXT --json` |
| What did I use yesterday from 9 to noon? | `patina activity timeline --date yesterday --from 09:00 --to 12:00 --json` |

Search matches visible names by substring. Inspect the returned IDs before attributing a match. Narrow a timeline to one app with `--app ID` or request website intervals with `--web`. Timelines cover one local day and exclude the end time. For a recurring time of day, summaries accept `--period` with `overnight` (00–06), `morning` (06–12), `afternoon` (12–18) or `evening` (18–24).

For an explicit title request, narrow `patina activity titles --range RANGE --json` with `--app ID` or `--query TEXT`. For exact intervals use `--app ID --title TEXT` without `--query`. Use activity IDs here. Classification IDs belong to a separate list.

## Build a report

Use local calendar dates and name the actual range. Follow any dates the user gave. For a weekly or monthly recap without dates, use the last complete week (Monday through Sunday) or month. `this-week` and `this-month` run through today. For a year or custom period use inclusive dates such as `--range 2024-01-01..2024-12-31` (up to 366 days per query). For the current year stop at today. Label partial periods with the cutoff.

- **Daily** — Lead with recorded time and the main apps or categories. Use a timeline only when the question needs the sequence or timing.
- **Weekly** — Highlight the leading uses of time. For a week-over-week report, query `last-week` and the preceding Monday–Sunday using explicit dates. Query apps and websites separately when both are requested.
- **Monthly or annual** — Summarize the main shifts by category or app. Use `--interval day` to group into local weeks or months when a trend matters. Align each row's `daily_ms` with the local dates in `data.days_ms` by index.

## Compare like with like

Read `data.total_ms` once per summary. It covers the full result across pages. Search totals cover matches only. Name the denominator for shares. A site's share of web time uses the website total. Its share of overall recorded time uses the app total. Skip percentages with a zero denominator.

Use `--limit` for a top list. For the largest increases or decreases, collect **all pages of both periods**. Match the union of IDs within each dimension. Count an absent ID as zero recorded time only after verifying coverage. When the baseline is zero, report the added time without a growth rate.

Use the same filters for both periods. Compare completed periods or match elapsed dates for a period in progress. For unequal months, distinguish total change from change per calendar day. Compute differences in milliseconds before rounding to readable units. Give the absolute change and, when useful, the percentage relative to a positive baseline.

Lead with the answer and the few numbers that support it. Explain overlap when showing both views. For example, 20 minutes on a site during 30 minutes in a browser still accounts for 30 minutes of app time. Category history reflects current assignments.

For habit questions, check how often a pattern recurs across days and whether one outlier drives the result. State the evidence and any tracking gaps. Avoid inferring intent, productivity or unrecorded activity from app names, anonymous time or gaps.

## Export scope

For a requested `patina export`, specify `--range`, `--format` (`csv`, `markdown`, `parquet` or `sqlite`), `--output` and `--json`. Use a new absolute drive path in an existing local directory outside the profile. Resolve a missing destination before writing. Never overwrite. Report `data.output`, `data.rows` and, when present, `data.excluded` (records without a usable interval) without reproducing private records. If the reply is lost, check the destination. File existence alone cannot prove completeness.

The [default selection](../../../../apps/patina/src/requests/cli.rs) includes domains. Use comma-separated `--fields` for requested columns. Exports include whole records overlapping the dates, even across midnight. For a single app or time of day, use a filtered timeline. Only save a derived report if requested and label the filter. Avoid overbroad raw exports.
