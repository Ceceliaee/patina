//! One HTTPS exchange. The connector sees only a checked IP for the target.
//! The certificate, SNI and Host header still identify the original website.
use super::{accept_response, append_chunk, public_host, Route};
use http_body_util::{BodyExt, Empty};
use hyper::{body::Bytes, client::conn::http1, header, Request, Uri};
use hyper_rustls::{ConfigBuilderExt, FixedServerNameResolver, HttpsConnectorBuilder};
use hyper_util::client::legacy::connect::proxy::{SocksV5, Tunnel};
use rustls::{pki_types::ServerName, ClientConfig};
use std::net::SocketAddr;
use tower_service::Service;
use url::Url;

fn tls_config() -> Option<ClientConfig> {
    Some(
        ClientConfig::builder_with_provider(rustls::crypto::ring::default_provider().into())
            .with_safe_default_protocol_versions()
            .ok()?
            .with_webpki_roots()
            .with_no_client_auth(),
    )
}

fn icon_request(url: &Url) -> Option<Request<Empty<Bytes>>> {
    Request::get(url.path())
        .header(header::HOST, public_host(url)?)
        .header(
            header::ACCEPT,
            "image/png, image/x-icon, image/vnd.microsoft.icon, image/jpeg, image/gif",
        )
        .header(header::CONNECTION, "close")
        .body(Empty::new())
        .ok()
}

pub(super) async fn fetch(url: &Url, addresses: &[SocketAddr], route: Route) -> Option<Vec<u8>> {
    let request = icon_request(url)?;
    let tls = tls_config()?;
    let name = ServerName::try_from(public_host(url)?.to_owned()).ok()?;
    let origin = HttpsConnectorBuilder::new()
        .with_tls_config(tls.clone())
        .https_only()
        .with_server_name_resolver(FixedServerNameResolver::new(name))
        .enable_http1();
    let target = |addr: &SocketAddr| format!("https://{addr}/").parse::<Uri>().ok();
    if route == Route::Direct {
        let mut connector = origin.build();
        for addr in addresses {
            if let Ok(io) = connector.call(target(addr)?).await {
                return exchange(io, request).await;
            }
        }
        return None;
    }

    // Never use an automatic connector here. The chosen proxy is the only
    // endpoint we may open, even when authentication or the handshake fails.
    let proxy = HttpsConnectorBuilder::new()
        .with_tls_config(tls)
        .https_or_http()
        .enable_http1()
        .build();
    let address = addresses
        .iter()
        .find(|addr| addr.is_ipv4())
        .or_else(|| addresses.first())?;
    let destination = target(address)?;
    let io = match route {
        Route::Tunnel(endpoint) => origin
            .wrap_connector(Tunnel::new(endpoint, proxy))
            .call(destination)
            .await
            .ok()?,
        Route::Socks5(endpoint) => origin
            .wrap_connector(SocksV5::new(endpoint, proxy).send_optimistically(false))
            .call(destination)
            .await
            .ok()?,
        Route::Direct => return None,
    };
    exchange(io, request).await
}

async fn exchange(
    io: impl hyper::rt::Read + hyper::rt::Write + Unpin,
    request: Request<Empty<Bytes>>,
) -> Option<Vec<u8>> {
    let (mut sender, connection) = http1::Builder::new()
        .max_buf_size(16 * 1024)
        .handshake(io)
        .await
        .ok()?;
    let receive = async move {
        let mut response = sender.send_request(request).await.ok()?;
        let length = response
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok()?.parse().ok());
        if !accept_response(response.status(), response.headers(), length) {
            return None;
        }
        let mut bytes = Vec::new();
        while let Some(frame) = response.body_mut().frame().await {
            if let Some(chunk) = frame.ok()?.data_ref() {
                append_chunk(&mut bytes, chunk)?;
            }
        }
        Some(bytes)
    };
    // Drive the socket in this task. Cancellation or expiry drops the entire
    // exchange; no background connection pool survives the observation.
    tokio::pin!(receive);
    tokio::select! {
        result = &mut receive => result,
        _ = connection => receive.await,
    }
}

#[cfg(test)]
mod tests;
