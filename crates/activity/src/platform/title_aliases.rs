use futures_util::future::{ready, BoxFuture, FutureExt, Shared};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub(crate) type AliasMap = BTreeMap<String, Vec<String>>;
pub(crate) type AliasProvider = fn() -> Result<AliasMap, String>;
type Lookup = Shared<BoxFuture<'static, (Instant, Option<Arc<AliasMap>>)>>;

/// The title report can await Windows metadata. Foreground timing must proceed while it loads.
#[derive(Default)]
pub(crate) struct LocalTitleAliases {
    provider: Option<AliasProvider>,
    lookup: Mutex<Option<Lookup>>,
}

impl LocalTitleAliases {
    pub(crate) fn new(provider: AliasProvider) -> Self {
        Self {
            provider: Some(provider),
            ..Self::default()
        }
    }

    fn lookup(&self) -> Lookup {
        let mut slot = self.lookup.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cached) = &*slot {
            if cached
                .peek()
                .is_none_or(|(expiry, _)| *expiry > Instant::now())
            {
                return cached.clone();
            }
        }
        let lookup = match self.provider {
            Some(provider) => {
                let work = tokio::task::spawn_blocking(provider);
                async move {
                    let names = work.await.ok().and_then(Result::ok).map(Arc::new);
                    let ttl = Duration::from_secs(if names.is_some() { 600 } else { 10 });
                    (Instant::now() + ttl, names)
                }
                .boxed()
                .shared()
            }
            None => ready((
                Instant::now() + Duration::from_secs(600),
                Some(Arc::default()),
            ))
            .boxed()
            .shared(),
        };
        *slot = Some(lookup.clone());
        lookup
    }

    pub(crate) async fn read(&self) -> Result<Arc<AliasMap>, String> {
        self.lookup()
            .await
            .1
            .ok_or_else(|| "local window title aliases are unavailable".into())
    }

    pub(crate) fn available_for_capture(&self) -> Option<Arc<AliasMap>> {
        self.lookup().now_or_never().and_then(|(_, names)| names)
    }
}
