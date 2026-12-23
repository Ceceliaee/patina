use super::*;
use crate::features::source_icon::{embedded_source, favicon};

impl History {
    pub(super) fn load_favicons(&mut self, cx: &mut Context<Self>) {
        if self.favicon_read.is_some() {
            // A refresh may replace an address while another icon is decoding.
            self.favicon_refresh_pending = true;
            return;
        }
        let Some(day) = (if self.web {
            self.data.as_ref()
        } else {
            self.web_data.as_ref()
        }) else {
            return;
        };
        let missing: Vec<_> = day
            .favicons
            .iter()
            .filter(|(key, _)| {
                self.target
                    .as_ref()
                    .is_none_or(|(target, _)| target == *key)
            })
            .filter(|(key, url)| {
                key.as_str() != "activity:anonymous"
                    && embedded_source(url)
                    && self.icons.get(*key).and_then(|i| i.source.as_ref()) != Some(*url)
            })
            .map(|(key, url)| (key.clone(), url.clone()))
            .collect();
        if missing.is_empty() {
            return;
        }
        let renderer = cx.svg_renderer();
        self.favicon_read = Some(cx.spawn(async move |view, cx| {
            for (key, source) in missing {
                let renderer = renderer.clone();
                let (mut send, receive) = futures::channel::oneshot::channel();
                cx.background_executor()
                    .spawn(async move {
                        let icon =
                            favicon(&source, renderer, send.cancellation())
                                .await
                                .map(|bytes| HistoryIcon {
                                    color: patina_activity_model::icon_color(&bytes),
                                    image: Arc::new(Image::from_bytes(ImageFormat::Png, bytes)),
                                    source: Some(source),
                                });
                        let _ = send.send(icon);
                    })
                    .detach();
                let Ok(Some(icon)) = receive.await else {
                    continue;
                };
                if view
                    .update(cx, |this, cx| {
                        let day = if this.web {
                            this.data.as_ref()
                        } else {
                            this.web_data.as_ref()
                        };
                        if day.is_some_and(|d| d.favicons.get(&key) == icon.source.as_ref()) {
                            this.icons.insert(key, icon);
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    return;
                }
            }
            let _ = view.update(cx, |this, cx| {
                this.favicon_read = None;
                if std::mem::take(&mut this.favicon_refresh_pending) {
                    this.load_favicons(cx);
                }
            });
        }));
    }
}
