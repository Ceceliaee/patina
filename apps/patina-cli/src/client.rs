use patina_cli_protocol::{self as wire, Error, Message, Reply, Request, pipe::Endpoint};
use std::{env, path::PathBuf, time::Duration};
use tokio::net::windows::named_pipe::ClientOptions;

pub fn execute(request: Request, parent: Option<PathBuf>) -> Result<Reply, Error> {
    let parent = parent.or_else(|| {
        env::var_os("PATINA_PROFILE_PARENT")
            .or_else(|| env::var_os("PATINA_GPUI_PROFILE_PARENT"))
            .map(PathBuf::from)
    });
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
