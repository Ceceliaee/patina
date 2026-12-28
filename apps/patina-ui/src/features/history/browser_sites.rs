use super::{History, Palette, duration, label, text};
use gpui_kit::{
    base::{Button, TestSupportExt},
    prelude::*,
    *,
};
use quietpro::Icon;

impl History {
    pub(super) fn browser_toggle(
        &self,
        key: &str,
        name: &str,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let scale = self.layout_scale;
        let open = self.expanded_browsers.contains(key);
        let icon = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let action = text(
            self.client.locale.get(),
            if open {
                "history.browserCollapse"
            } else {
                "history.browserExpand"
            },
        );
        let key = key.to_owned();
        Button::new(SharedString::from(format!("browser-toggle-{key}")))
            .accessibility_label(format!("{action} · {name}"))
            .aria_expanded(open)
            .flex()
            .items_center()
            .justify_start()
            .w_full()
            .min_w_0()
            .h(px(20. * scale))
            .gap(px(4. * scale))
            .cursor_pointer()
            .hover(move |s| s.text_color(colors.accent))
            .focus_visible(move |s| s.bg(colors.track))
            .child(label(name.to_owned()).min_w_0().truncate())
            .child(
                quietpro::glyph(icon, colors.secondary)
                    .size(px(14. * scale))
                    .flex_none(),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                this.detail_load.cancel();
                if !this.expanded_browsers.remove(&key) {
                    this.expanded_browsers.insert(key.clone());
                }
                cx.notify();
            }))
            .into_any_element()
    }

    pub(super) fn browser_breakdown(
        &self,
        hosts: &[(String, i64)],
        total: i64,
        colors: Palette,
    ) -> Div {
        let scale = self.layout_scale;
        let locale = self.client.locale.get();
        let mut list = div()
            .flex()
            .flex_col()
            .flex_none()
            .min_w_0()
            .ml(px(32. * scale))
            .mr(px(8. * scale))
            .pb(px(6. * scale))
            .text_size(px(13. * scale))
            .line_height(px(20. * scale))
            .text_color(colors.secondary);
        if !self.web_enabled || hosts.is_empty() {
            let message = if self.web_enabled {
                "history.browserEmpty"
            } else {
                "history.browserDisabled"
            };
            return list.child(
                label(text(locale, message))
                    .id("browser-sites-empty")
                    .test_support(),
            );
        }
        let mut remaining = total;
        for (index, (host, ms)) in hosts.iter().enumerate() {
            remaining -= ms;
            let name = label(host.clone())
                .id(SharedString::from(format!("browser-host-{index}")))
                .test_support()
                .relative()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(colors.text);
            list = list.child(
                site_row(scale)
                    .child(
                        quietpro::glyph(Icon::Globe, colors.secondary)
                            .size(px(14. * scale))
                            .flex_none(),
                    )
                    .child(quietpro::with_text_tooltip(name, host.clone(), colors))
                    .child(site_time(*ms).id(("browser-time", index)).test_support()),
            );
        }
        if remaining > 0 {
            list = list.child(
                site_row(scale)
                    .id("browser-sites-unknown")
                    .test_support()
                    .child(
                        label(text(locale, "history.browserUnknown"))
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(
                        site_time(remaining)
                            .id("browser-unknown-time")
                            .test_support(),
                    ),
            );
        }
        list
    }
}

fn site_row(scale: f32) -> Div {
    div()
        .flex()
        .items_center()
        .flex_none()
        .min_w_0()
        .h(px(27. * scale))
        .gap(px(8. * scale))
}

fn site_time(ms: i64) -> Stateful<Div> {
    let time = if ms < 1000 {
        "<1s".to_owned()
    } else if ms >= 60_000 && ms % 60_000 >= 1000 {
        format!("{} {}s", duration(ms), (ms / 1000) % 60)
    } else {
        duration(ms)
    };
    label(time).flex_none().whitespace_nowrap()
}
