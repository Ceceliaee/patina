//! One Firefox favicon request. The caller owns consent, the page/host match,
//! path selection, scheduling and cache lifetime. Failures leave no diagnostics
//! containing a visited domain or request URL.

use crate::domain::{web_activity::MAX_FAVICON_URL_UNITS, web_links::registrable_domain};
use base64::Engine;
use hyper::{header, StatusCode};
use image::{ImageFormat, ImageOutputFormat};
use route::Route;
use std::{io::Cursor, net::SocketAddr, time::Duration};
use url::Url;

mod route;
mod transport;

const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_BYTES: usize = 256 * 1024;
const MAX_SIDE: u32 = 512;
const MAX_ADDRESSES: usize = 32;

pub(crate) struct Request {
    url: Url,
    addresses: Vec<SocketAddr>,
    route: Route,
    deadline: tokio::time::Instant,
}

pub(crate) async fn resolve(url: Url) -> Option<Request> {
    let deadline = tokio::time::Instant::now() + TIMEOUT;
    tokio::time::timeout_at(deadline, async move {
        let host = public_host(&url)?;
        let route = route::current(host).await?;
        // Use an absolute DNS name to avoid local search suffixes. Keep the
        // original hostname for the HTTPS Host header and TLS verification.
        let addresses = tokio::net::lookup_host((format!("{host}."), 443))
            .await
            .ok()?
            .take(MAX_ADDRESSES + 1)
            .collect::<Vec<_>>();
        if !all_public(&addresses) {
            return None;
        }
        Some(Request {
            url,
            addresses,
            route,
            deadline,
        })
    })
    .await
    .ok()?
}

pub(crate) async fn download(pending: Request) -> Option<String> {
    // Rechecking recording permission between DNS and GET uses the same budget.
    if tokio::time::Instant::now() >= pending.deadline {
        return None;
    }
    tokio::time::timeout_at(pending.deadline, async move {
        let current = route::current(public_host(&pending.url)?).await?;
        if current != pending.route || tokio::time::Instant::now() >= pending.deadline {
            return None;
        }
        let bytes = transport::fetch(&pending.url, &pending.addresses, pending.route).await?;
        tokio::task::spawn_blocking(move || png_source(&bytes))
            .await
            .ok()?
    })
    .await
    .ok()?
}

fn public_host(url: &Url) -> Option<&str> {
    let host = url.domain()?;
    if url.scheme() != "https"
        || url.port_or_known_default() != Some(443)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || host.ends_with('.')
        || host.ends_with(".arpa")
        || host.ends_with(".onion")
    {
        return None;
    }
    // Valid DNS labels and a known public suffix, excluding bare suffixes,
    // single-label hosts, localhost, local networks and unregistered TLDs.
    registrable_domain(host)?;
    Some(host)
}

fn public_address(address: &SocketAddr) -> bool {
    if address.port() != 443 {
        return false;
    }
    match address {
        SocketAddr::V4(addr) => !matches!(
            addr.ip().octets(),
            [0 | 10 | 127 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 168, ..]
                | [192, 0, 0 | 2, _]
                | [192, 31, 196, _]
                | [192, 52, 193, _]
                | [192, 88, 99, _]
                | [192, 175, 48, _]
                | [198, 18..=19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
                | [168, 63, 129, 16] // Azure virtual host services
        ),
        SocketAddr::V6(addr) => {
            // Only native global unicast. This also excludes mapped IPv4,
            // NAT64, local scopes and multicast. Reject transition protocols,
            // protocol assignments, documentation and special-service prefixes.
            let [first, second, third, ..] = addr.ip().segments();
            addr.scope_id() == 0
                && (0x2000..=0x3fff).contains(&first)
                && !matches!(
                    (first, second, third),
                    (0x2001, 0..=0x01ff | 0x0db8, _)
                        | (0x2002 | 0x3ffe, _, _)
                        | (0x3fff, 0..=0x0fff, _)
                        | (0x2620, 0x004f, 0x8000)
                )
        }
    }
}

fn all_public(addresses: &[SocketAddr]) -> bool {
    !addresses.is_empty()
        && addresses.len() <= MAX_ADDRESSES
        && addresses.iter().all(public_address)
}

fn accept_response(status: StatusCode, headers: &header::HeaderMap, length: Option<u64>) -> bool {
    if status != StatusCode::OK
        || length.is_some_and(|n| n == 0 || n > MAX_BYTES as u64)
        || headers.contains_key(header::CONTENT_ENCODING)
    {
        return false;
    }
    let Some(value) = headers
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
    else {
        return false;
    };
    let mime = value.split(';').next().unwrap_or_default().trim();
    [
        "image/png",
        "image/x-icon",
        "image/vnd.microsoft.icon",
        "image/ico",
        "image/jpeg",
        "image/gif",
        "application/octet-stream",
    ]
    .iter()
    .any(|m| mime.eq_ignore_ascii_case(m))
}

fn append_chunk(bytes: &mut Vec<u8>, chunk: &[u8]) -> Option<()> {
    if bytes.len().checked_add(chunk.len())? > MAX_BYTES {
        return None;
    }
    bytes.extend_from_slice(chunk);
    Some(())
}

fn png_source(bytes: &[u8]) -> Option<String> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let format = image::guess_format(bytes).ok()?;
    // Do not invoke a renderer for downloaded content. In image 0.24 the
    // WebP decoder reads image data before Reader applies dimension limits.
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Ico | ImageFormat::Jpeg | ImageFormat::Gif
    ) {
        return None;
    }
    let mut limits = image::io::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(4 * 1024 * 1024);
    let mut reader = image::io::Reader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    if decoded.width() == 0 || decoded.height() == 0 {
        return None;
    }
    let pixels = decoded.thumbnail(32, 32).into_rgba8();
    if !pixels.pixels().any(|pixel| pixel[3] != 0) {
        return None;
    }
    let mut png = Cursor::new(Vec::new());
    pixels.write_to(&mut png, ImageOutputFormat::Png).ok()?;
    let mut source = String::from("data:image/png;base64,");
    base64::engine::general_purpose::STANDARD.encode_string(png.into_inner(), &mut source);
    (source.len() <= MAX_FAVICON_URL_UNITS).then_some(source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_public_or_identifying_urls_before_dns() {
        for source in [
            "http://site.example.com/favicon.ico",
            "https://site.example.com:444/favicon.ico",
            "https://user:secret@site.example.com/icon.png",
            "https://site.example.com/favicon.ico?q=private",
            "https://site.example.com/favicon.ico#private",
            "https://127.1/favicon.ico",
            "https://8.8.8.8/favicon.ico",
            "https://[2001:4860:4860::8888]/favicon.ico",
            "https://localhost/favicon.ico",
            "https://intranet/favicon.ico",
            "https://host.local/favicon.ico",
            "https://host.internal/favicon.ico",
            "https://host.onion/favicon.ico",
            "https://private.home.arpa/favicon.ico",
            "https://co.uk/favicon.ico",
            "https://example.com./favicon.ico",
        ] {
            assert!(
                public_host(&Url::parse(source).unwrap()).is_none(),
                "{source}"
            );
        }
        let url = Url::parse("https://site.example.com:443/favicon.ico").unwrap();
        assert_eq!(public_host(&url), Some("site.example.com"));
    }

    #[test]
    fn rejects_mixed_dns_and_excess_answers() {
        let v4: SocketAddr = "8.8.8.8:443".parse().unwrap();
        let v6: SocketAddr = "[2606:4700:4700::1111]:443".parse().unwrap();
        for blocked in [
            "0.1.2.3",
            "10.1.2.3",
            "100.64.0.1",
            "100.127.255.254",
            "127.0.0.1",
            "168.63.129.16",
            "169.254.169.254",
            "172.31.1.2",
            "192.0.0.9",
            "192.0.2.3",
            "192.88.99.1",
            "192.168.1.1",
            "198.18.0.1",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:10.0.0.1",
            "64:ff9b::1",
            "100::1",
            "2001::1",
            "2001:2::1",
            "2001:db8::1",
            "2002::1",
            "2620:4f:8000::1",
            "3fff::1",
            "fd00::1",
            "fe80::1",
            "ff02::1",
        ] {
            let addr = SocketAddr::new(blocked.parse().unwrap(), 443);
            assert!(!all_public(&[v4, addr, v6]), "{blocked}");
        }
        assert!(!all_public(&[]));
        assert!(!all_public(&[v4; MAX_ADDRESSES + 1]));
        assert!(!all_public(&[SocketAddr::new(v4.ip(), 80)]));
        assert!(all_public(&[v4, v6]));
    }

    #[test]
    fn refuses_redirects_encoded_bodies_and_oversized_chunks() {
        let mut headers = header::HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, "image/x-icon".parse().unwrap());
        assert!(accept_response(StatusCode::OK, &headers, None));
        assert!(!accept_response(StatusCode::FOUND, &headers, None));
        assert!(!accept_response(
            StatusCode::OK,
            &headers,
            Some(MAX_BYTES as u64 + 1)
        ));
        headers.insert(header::CONTENT_ENCODING, "gzip".parse().unwrap());
        assert!(!accept_response(StatusCode::OK, &headers, Some(200)));
        headers.remove(header::CONTENT_ENCODING);
        headers.insert(header::CONTENT_TYPE, "image/svg+xml".parse().unwrap());
        assert!(!accept_response(StatusCode::OK, &headers, Some(200)));
        let mut bytes = vec![0; MAX_BYTES - 10];
        assert!(append_chunk(&mut bytes, &[0; 10]).is_some());
        assert!(append_chunk(&mut bytes, &[1]).is_none());
        assert_eq!(bytes.len(), MAX_BYTES);
    }

    fn fixture(format: ImageOutputFormat, width: u32, alpha: u8) -> Vec<u8> {
        let pixels = image::RgbaImage::from_pixel(width, 32, image::Rgba([64, 120, 160, alpha]));
        let mut file = Cursor::new(Vec::new());
        pixels.write_to(&mut file, format).unwrap();
        file.into_inner()
    }

    #[test]
    fn converts_raster_and_ico_to_visible_bounded_png() {
        for format in [
            ImageOutputFormat::Png,
            ImageOutputFormat::Ico,
            ImageOutputFormat::Gif,
            ImageOutputFormat::Jpeg(90),
        ] {
            let source = png_source(&fixture(format, 64, 255)).unwrap();
            assert!(source.len() <= MAX_FAVICON_URL_UNITS);
            let png = base64::engine::general_purpose::STANDARD
                .decode(source.strip_prefix("data:image/png;base64,").unwrap())
                .unwrap();
            assert!(crate::domain::color::has_visible_icon_pixels(&png));
            let decoded = image::load_from_memory_with_format(&png, ImageFormat::Png).unwrap();
            assert_eq!((decoded.width(), decoded.height()), (32, 16));
        }
    }

    #[test]
    fn rejects_invalid_transparent_and_oversized_images() {
        assert!(png_source(b"<svg/>").is_none());
        assert!(png_source(b"\x89PNG\r\n\x1a\n").is_none());
        assert!(png_source(&fixture(ImageOutputFormat::Png, 64, 0)).is_none());
        assert!(png_source(&fixture(ImageOutputFormat::Png, MAX_SIDE + 1, 255)).is_none());
        let mut padded = fixture(ImageOutputFormat::Png, 64, 255);
        padded.resize(MAX_BYTES + 1, 0);
        assert!(png_source(&padded).is_none());
    }
}
