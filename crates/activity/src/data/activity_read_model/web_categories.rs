use crate::domain::{
    classification::{ClassificationSnapshot, ResolvedCategory},
    web_activity::WEB_ACTIVITY_OBSERVATION_TTL_MS,
};
use futures_util::TryStreamExt;
use sqlx::{Sqlite, Transaction};
use std::{collections::HashMap, sync::Arc};

#[derive(Default)]
pub(crate) struct WebCategories {
    sessions: HashMap<i64, Vec<Span>>,
}
struct Span {
    start: i64,
    end: i64,
    category: Arc<ResolvedCategory>,
}

struct Event {
    time: i64,
    site: usize,
    enters: bool,
}

impl WebCategories {
    pub(crate) async fn load(
        tx: &mut Transaction<'_, Sqlite>,
        mapping: &ClassificationSnapshot,
        start: i64,
        end: i64,
        live: i64,
    ) -> Result<Self, String> {
        if !mapping.has_web_categories() || start >= end {
            return Ok(Self::default());
        }
        // Start with sessions so a recent range can use the end-time index before
        // looking up linked pages. The web time index only leads with start_time.
        let mut rows = sqlx::query_as::<_, (i64, String, i64, i64)>(
            "SELECT s.id,w.normalized_domain,MAX(s.start_time,w.start_time,?1),
                    MIN(COALESCE(s.end_time,?3),COALESCE(w.end_time,w.updated_at+?4),?2)
             FROM sessions s
             CROSS JOIN web_activity_native_sessions link ON link.session_id=s.id
             CROSS JOIN web_activity_segments w ON w.id=link.segment_id
             WHERE s.start_time < ?2 AND (s.end_time > ?1 OR s.end_time IS NULL)
               AND w.start_time < ?2 AND (w.end_time > ?1 OR w.end_time IS NULL)
               AND w.browser_exe_name=s.exe_name COLLATE NOCASE",
        )
        .bind(start)
        .bind(end)
        .bind(live)
        .bind(WEB_ACTIVITY_OBSERVATION_TTL_MS)
        .fetch(&mut **tx);
        let mut domains = HashMap::new();
        let mut owners = HashMap::new();
        let mut categories = Vec::new();
        let mut events = HashMap::<i64, Vec<Event>>::new();
        while let Some((id, domain, lo, hi)) = rows
            .try_next()
            .await
            .map_err(|e| format!("read linked web activity: {e}"))?
        {
            if hi <= lo {
                continue;
            }
            let Some(site) = *domains.entry(domain).or_insert_with_key(|domain| {
                let category = mapping.resolve_tracked_web_category(domain)?;
                let index = owners.entry(mapping.web_owner(domain)).or_insert_with(|| {
                    categories.push(Arc::new(category));
                    categories.len() - 1
                });
                Some(*index)
            }) else {
                continue;
            };
            let session = events.entry(id).or_default();
            session.push(Event {
                time: lo,
                site,
                enters: true,
            });
            session.push(Event {
                time: hi,
                site,
                enters: false,
            });
        }
        let mut result = Self::default();
        for (id, mut points) in events {
            points.sort_unstable_by_key(|e| e.time);
            let mut active = HashMap::<usize, usize>::new();
            let mut prev = points[0].time;
            for e in points {
                // Multiple observations of one site count once. Conflicting sites
                // leave the application category in place for just their overlap.
                if e.time > prev && active.len() == 1 {
                    let c = &categories[*active.keys().next().unwrap()];
                    if c.id != "other" {
                        let spans = result.sessions.entry(id).or_default();
                        if let Some(last) = spans
                            .last_mut()
                            .filter(|s| s.end == prev && s.category.id == c.id)
                        {
                            last.end = e.time;
                        } else {
                            spans.push(Span {
                                start: prev,
                                end: e.time,
                                category: c.clone(),
                            });
                        }
                    }
                }
                if e.enters {
                    *active.entry(e.site).or_default() += 1;
                } else if let Some(n) = active.get_mut(&e.site) {
                    *n -= 1;
                    if *n == 0 {
                        active.remove(&e.site);
                    }
                }
                prev = e.time;
            }
        }
        Ok(result)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    pub(super) fn ranges(&self) -> impl Iterator<Item = (i64, i64)> + '_ {
        self.sessions.values().flatten().map(|s| (s.start, s.end))
    }

    pub(crate) fn visit(
        &self,
        session: Option<i64>,
        start: i64,
        end: i64,
        mut emit: impl FnMut(i64, i64, Option<&Arc<ResolvedCategory>>),
    ) {
        let mut at = start;
        if let Some(spans) = session.and_then(|id| self.sessions.get(&id)) {
            for span in &spans[spans.partition_point(|s| s.end <= start)..] {
                if span.start >= end {
                    break;
                }
                if at < span.start {
                    emit(at, span.start, None);
                }
                let next = span.end.min(end);
                emit(at.max(span.start), next, Some(&span.category));
                at = next;
            }
        }
        if at < end {
            emit(at, end, None);
        }
    }
}
