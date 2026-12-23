pub(crate) mod cache;
use base64::Engine;
use futures::future::{Either, select};
use gpui_kit::*;

pub(super) use patina_activity_model::web_activity::is_embedded_favicon as embedded_source;

fn embedded_favicon(source: &str, renderer: SvgRenderer) -> Option<Vec<u8>> {
    let data = patina_activity_model::web_activity::embedded_favicon_data(source)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    decode_favicon(&bytes, renderer)
}

pub(crate) async fn favicon(
    source: &str,
    renderer: SvgRenderer,
    canceled: impl std::future::Future<Output = ()>,
) -> Option<Vec<u8>> {
    static LOCAL: async_lock::Semaphore = async_lock::Semaphore::new(2);
    if !embedded_source(source) {
        return None;
    }
    let acquire = std::pin::pin!(LOCAL.acquire());
    let _running = match select(std::pin::pin!(canceled), acquire).await {
        Either::Left(_) => return None,
        Either::Right((slot, _)) => slot,
    };
    embedded_favicon(source, renderer)
}

fn decode_favicon(bytes: &[u8], renderer: SvgRenderer) -> Option<Vec<u8>> {
    if let Some(png) = patina_activity_model::icon_png(bytes) {
        return Some(png);
    }
    if bytes.len() > 4 * 1024 * 1024 {
        return None;
    }
    let svg = renderer.parse_svg(bytes).ok()?;
    let raster = renderer
        .render_parsed(
            &svg,
            SvgSize::Size(size(DevicePixels(64), DevicePixels(64))),
        )
        .ok()?;
    patina_activity_model::icon_png_from_bgra(
        raster.as_bytes(0)?,
        raster.size(0).width.0 as u32,
        raster.size(0).height.0 as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::decode_favicon;
    use gpui_kit::SvgRenderer;
    use std::sync::Arc;

    #[test]
    fn svg_favicon_preserves_color_and_rejects_invalid_data() {
        let renderer = SvgRenderer::new(Arc::new(()));
        let png = decode_favicon(br##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="16"><path fill="#2060c0" d="M0 0h32v16H0z"/></svg>"##, renderer.clone()).unwrap();
        assert_eq!(patina_activity_model::icon_color(&png), Some(0x2060c0));
        assert!(decode_favicon(b"invalid favicon", renderer.clone()).is_none());
        for source in [
            "data:image/png;base64,broken!",
            "data:image/png;base64,bm90LWFuLWltYWdl",
            "data:image/svg+xml;base64,PHN2Zw==",
        ] {
            assert!(super::embedded_favicon(source, renderer.clone()).is_none());
        }
    }

    #[test]
    fn stored_icon_addresses_never_become_image_requests() {
        let renderer = SvgRenderer::new(Arc::new(()));
        for address in [
            "http://from-csv.example/icon.png",
            "https://from-backup.example/icon.png",
            "file:///old/icon.png",
            "data:text/plain;base64,eA==",
        ] {
            assert!(!super::embedded_source(address));
            assert!(super::embedded_favicon(address, renderer.clone()).is_none());
        }
    }
}
