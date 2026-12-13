mod activity;
use super::DesktopRequests;
use patina_activity::{ActivityError, CurrentActivity, batch};
use patina_cli_protocol::{Error, Kind, Page, Reply, Request};
use serde_json::json;

impl DesktopRequests {
    pub(crate) async fn handle_cli(&self, request: Request) -> Reply {
        match request {
            Request::Status | Request::Pause | Request::Resume => {
                if !matches!(request, Request::Status) {
                    let paused = matches!(request, Request::Pause);
                    if self.recording.paused() != paused
                        && self.recording.set_paused(paused).await.is_err()
                    {
                        return Reply::fail(Error::Failed);
                    }
                    let _ = self.tray.update_recording(self.recording.paused());
                }
                Reply::ok(
                    json!({"profile":self.cli.profile,"paused":self.recording.paused(),"last_sample_ms":self.recording.last_successful_sample_ms(),"version":env!("CARGO_PKG_VERSION")}),
                )
            }
            Request::Current => Reply::ok(match self.recording.current_activity() {
                CurrentActivity::Recording {
                    app_name,
                    sustained,
                } => json!({"state":"recording","app":app_name,"sustained":sustained}),
                CurrentActivity::Inactive => json!({"state":"idle"}),
                CurrentActivity::Waiting => json!({"state":"waiting"}),
                CurrentActivity::Paused => json!({"state":"paused"}),
                CurrentActivity::Unavailable => json!({"state":"unavailable"}),
            }),
            Request::List { .. } | Request::Categories => {
                let Ok(rules) = self.classification.load_classification_rules().await else {
                    return Reply::fail(Error::Failed);
                };
                if let Request::List { all, kind, page } = request {
                    let rows = batch::objects(&rules).into_values().filter(|row| {
                        (all || row.from == "other")
                            && kind.is_none_or(|k| row.id.starts_with("app:") == (k == Kind::App))
                    });
                    paged(json!({"profile":self.cli.profile}), rows, page)
                } else {
                    let items = rules
                        .categories
                        .into_iter()
                        .filter(|(id, _)| id != "anonymous")
                        .map(|(id, name)| json!({"id":id,"name":name}))
                        .collect::<Vec<_>>();
                    Reply::ok(json!({"profile":self.cli.profile,"items":items}))
                }
            }
            Request::Preview { plan } => self.classify(plan, None).await,
            Request::Apply { plan, preview } => self.classify(plan, Some(&preview)).await,
            Request::Export {
                range,
                format,
                mut fields,
                output,
            } => {
                use patina_activity_model::views::storage::{ALL_EXPORT_FIELDS, ExportDataRequest};
                use std::path::{Component, Prefix};
                let Some(dates) = activity::Dates::parse(&range) else {
                    return Reply::fail(Error::InvalidInput);
                };
                if range.period != "all"
                    || !matches!(format.as_str(), "csv" | "markdown" | "parquet" | "sqlite")
                    || fields
                        .iter()
                        .any(|s| !ALL_EXPORT_FIELDS.contains(&s.as_str()))
                    || !output.is_absolute()
                    || !matches!(output.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
                    || output
                        .components()
                        .skip(1)
                        .any(|c| c.as_os_str().to_string_lossy().contains(':'))
                {
                    return Reply::fail(Error::InvalidInput);
                }
                if output.exists() {
                    return Reply::fail(Error::Conflict);
                }
                if fields.is_empty() {
                    fields = [
                        "record_type",
                        "category",
                        "start_time",
                        "end_time",
                        "duration_ms",
                        "app_name",
                        "domain",
                    ]
                    .map(String::from)
                    .to_vec();
                }
                let request = ExportDataRequest {
                    format: format.clone(),
                    output_path: output.to_string_lossy().into_owned(),
                    start_time: Some(dates.start.timestamp_millis()),
                    end_time: Some(dates.end.timestamp_millis()),
                    selected_fields: Some(fields),
                };
                match self.storage.export_new(request).await {
                    Ok(rows) => Reply::ok(json!({"output":output,"format":format,"rows":rows})),
                    Err(_) => Reply::fail(Error::Failed),
                }
            }
            request => {
                let queries = self.queries.queries.clone();
                let locale = self.preferences.locale();
                let last = self.recording.last_successful_sample_ms();
                self.queries
                    .runtime
                    .spawn(async move { activity::query(&queries, locale, last, request).await })
                    .await
                    .unwrap_or(Err(Error::Failed))
                    .unwrap_or_else(Reply::fail)
            }
        }
    }

    async fn classify(&self, plan: serde_json::Value, proof: Option<&str>) -> Reply {
        let Ok(plan) = serde_json::from_value::<batch::Plan>(plan) else {
            return Reply::fail(Error::InvalidInput);
        };
        if !plan.validate() {
            return Reply::fail(Error::InvalidInput);
        }
        match self
            .classification
            .batch(&self.cli.profile, plan, proof)
            .await
        {
            Ok(outcome) => {
                if proof.is_some() && outcome.changes_history {
                    self.tools.wake();
                }
                let mut result = Reply::ok(json!(outcome));
                if outcome.conflicts > 0 {
                    result.error = Some(Error::Conflict)
                }
                result
            }
            Err(ActivityError::Conflict(_)) => Reply::fail(Error::Conflict),
            Err(_) => Reply::fail(Error::Failed),
        }
    }
}

fn paged<T: serde::Serialize>(
    mut data: serde_json::Value,
    rows: impl Iterator<Item = T>,
    page: Page,
) -> Reply {
    if !(1..=1000).contains(&page.limit) {
        return Reply::fail(Error::InvalidInput);
    }
    let mut count = 0;
    let mut items = Vec::new();
    for row in rows {
        if count >= page.offset && items.len() < page.limit {
            items.push(row);
        }
        count += 1;
    }
    let end = page.offset.saturating_add(items.len());
    data["items"] = json!(items);
    data["count"] = json!(count);
    data["next_offset"] = json!((end < count).then_some(end));
    Reply::ok(data)
}
