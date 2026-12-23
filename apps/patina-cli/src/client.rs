use patina_cli_protocol::{self as wire, Error, Message, Reply, Request, pipe::Endpoint};
use std::{env, path::PathBuf, time::Duration};
use tokio::net::windows::named_pipe::ClientOptions;

fn profile_parent(
    parent: Option<PathBuf>,
    lookup: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    parent.or_else(|| {
        lookup("PATINA_PROFILE_PARENT")
            .or_else(|| lookup("PATINA_GPUI_PROFILE_PARENT"))
            .map(PathBuf::from)
    })
}

pub fn execute(request: Request, parent: Option<PathBuf>) -> Result<Reply, Error> {
    let parent = profile_parent(parent, |key| env::var_os(key));
    let exe = env::current_exe().map_err(|_| Error::Unavailable)?;
    let root = wire::profile::lookup(parent.as_deref()).map_err(|_| Error::Unavailable)?;
    let endpoint = Endpoint::new(exe.parent().ok_or(Error::Unavailable)?, &root)
        .map_err(|_| Error::Unavailable)?;
    let uncertain = if request.writes() {
        Error::UnknownOutcome
    } else {
        Error::Unavailable
    };
    let message = serde_json::to_vec(&Message {
        protocol: wire::VERSION,
        request,
    })
    .map_err(|_| Error::InvalidInput)?;
    if message.len() > wire::MAX_REQUEST {
        return Err(Error::TooLarge);
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Error::Unavailable)?;
    runtime.block_on(async {
        let mut pipe = ClientOptions::new().open(&endpoint.name).map_err(|e| {
            if e.raw_os_error() == Some(231) {
                Error::Busy
            } else {
                Error::Unavailable
            }
        })?;
        endpoint
            .verify_server(&pipe)
            .map_err(|_| Error::Unavailable)?;
        let reply: Reply = tokio::time::timeout(Duration::from_secs(60), async {
            wire::write(&mut pipe, &message).await?;
            wire::read(&mut pipe, wire::MAX_RESPONSE).await
        })
        .await
        .map_err(|_| uncertain)?
        .map_err(|_| uncertain)?;
        if reply.protocol != wire::VERSION {
            return Err(Error::Incompatible);
        }
        Ok(reply)
    })
}

#[test]
fn explicit_profile_precedes_current_and_legacy_overrides() {
    let both = |k: &str| {
        Some(
            if k == "PATINA_PROFILE_PARENT" {
                "current"
            } else {
                "legacy"
            }
            .into(),
        )
    };
    assert_eq!(
        profile_parent(Some("custom".into()), both),
        Some("custom".into())
    );
    assert_eq!(profile_parent(None, both), Some("current".into()));
    assert_eq!(
        profile_parent(None, |k| (k == "PATINA_GPUI_PROFILE_PARENT")
            .then(|| "legacy".into())),
        Some("legacy".into())
    );
    assert_eq!(profile_parent(None, |_| None), None);
}
