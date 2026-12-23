# Usage analysis

## Select the range and view

Use local dates and state the actual interval. Follow the user's dates. For an unspecified weekly or monthly recap, use the last complete week (Monday through Sunday) or month. `this-week` and `this-month` run through today. For a year or custom period, use inclusive dates such as `--range 2024-01-01..2024-12-31`, up to 366 days per query. Stop at today for the current year and label the cutoff.

| Question | Example |
| --- | --- |
| Total recorded time | `patina activity summary --range last-week --by app --json` |
| Most used sites | `patina activity summary --range yesterday --by website --limit 5 --json` |
| Daily category trend | `patina activity summary --range last-month --by category --interval day --json` |
| Time in a named app | `patina activity search --range last-week --by app --query TEXT --json` |
| Sequence of activity | `patina activity timeline --range yesterday --from 09:00 --to 12:00 --json` |

Replace placeholders with argument values. Search matches visible names by substring. Check IDs before attributing matches. Summaries can restrict each day with `--period overnight` (00–06), `morning` (06–12), `afternoon` (12–18) or `evening` (18–24).

For an app timeline add `--app ID`. For site intervals use `--web`. A timeline covers one local day. Each row in `data.items` is clipped to the requested interval. Convert `start_ms` and exclusive `end_ms` from Unix milliseconds to local time. Use `duration_ms` for the elapsed time.

Only for explicit title requests, narrow `patina activity titles --range RANGE --json` by `--app ID` or `--query TEXT`. Exact title intervals take `--app ID --title TEXT` without `--query`. Use activity IDs here.

## Compare and report

Use the app summary's `data.total_ms` once for overall recorded time. It covers all pages. Search totals only cover matches. A site used for 20 minutes during 30 minutes in a browser still accounts for 30 minutes of app time. For a site's share, specify whether the denominator is website time or total app time. Skip percentages if the denominator is zero.

For a week-over-week report, query `last-week` and the preceding Monday–Sunday by explicit dates. Query each requested dimension separately. Use `--limit` for rankings. To find the largest changes, collect **all pages of both periods** and join the union of IDs within each dimension. Only treat a missing ID as zero after confirming coverage. Report absolute change and compute percentage change only from a positive baseline.

Match filters and elapsed dates. For unequal months distinguish total time from time per calendar day. Align `data.items[].daily_ms` with `data.days_ms` by index before grouping into weeks or months. Calculate in milliseconds before rounding to readable durations.

Lead with the answer and supporting figures. Category history reflects current assignments. For habit claims, check recurrence across days, outliers and tracking gaps. Avoid inferring intent or productivity from names or missing time.

## Export scope

`patina export` writes whole records overlapping the requested dates, including records crossing midnight. It cannot limit the result to one app or part of a day. For that scope, use a filtered timeline and label any requested file as a derived report. The Markdown export sums overlapping raw records, so use the app summary for overall time.

Confirm the destination if missing. Use a new absolute local drive path in an existing directory outside the profile. Never overwrite.

`patina export --range yesterday --format csv --fields app_name,duration_ms --output PATH --json`

Choose `csv`, `markdown`, `parquet` or `sqlite`. The default includes app names and domains. Comma-separated `--fields` replaces the default set. Only include sensitive columns such as `window_title`, `page_title`, `url` or `favicon_url` when explicitly requested. Report `data.output`, `data.rows` and, when present, `data.excluded` (records without a usable interval). If the reply is lost, check the destination and disclose uncertainty. File existence alone cannot establish completeness.
