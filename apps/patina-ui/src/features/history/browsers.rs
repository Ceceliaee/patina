use super::*;

struct Browser {
    key: String,
    name: String,
    icon: Option<Arc<Image>>,
}

impl History {
    pub(super) fn reconcile_browser(&mut self, day: &HistoryDay) {
        if self
            .web_browser
            .as_ref()
            .is_some_and(|key| day.browser_sites.len() < 2 || !day.browser_sites.contains_key(key))
        {
            self.web_browser = None;
            self.distribution_scroll.set_offset(Default::default());
        }
    }

    fn browser_day(&self) -> Option<&timeline::DisplayDay> {
        self.web_data.as_ref().filter(|day| {
            self.by_web
                && self.web_enabled
                && (day.start..day.end).contains(&self.date)
                && day.browser_sites.len() > 1
        })
    }

    pub(super) fn filtered_websites(&self) -> Option<Vec<(&String, &String, i64)>> {
        let day = self.browser_day()?;
        let sites = day.browser_sites.get(self.web_browser.as_ref()?)?;
        // Keep names and icons with the original website owner. Build the index only
        // for a filtered day, never for the common all-browsers view.
        let indices = day.website_indices.get_or_init(|| {
            day.apps
                .iter()
                .enumerate()
                .map(|(i, (key, _, _))| (key.clone(), i))
                .collect()
        });
        Some(
            sites
                .iter()
                .filter_map(|(key, ms)| {
                    let (key, name, _) = day.apps.get(*indices.get(key)?)?;
                    Some((key, name, *ms))
                })
                .collect(),
        )
    }

    pub(super) fn browser_picker(
        &self,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let day = self.browser_day()?;
        let locale = self.client.locale.get();
        let scale = self.layout_scale;
        let browsers: Rc<[Browser]> = day
            .browser_sites
            .keys()
            .map(|key| {
                let name = self
                    .data
                    .iter()
                    .flat_map(|data| &data.apps)
                    .find(|(app, _, _)| app == key)
                    .map(|(_, name, _)| name.clone())
                    .unwrap_or_else(|| match key.as_str() {
                        "chrome.exe" => "Google Chrome".into(),
                        "msedge.exe" => "Microsoft Edge".into(),
                        "firefox.exe" => "Mozilla Firefox".into(),
                        _ => key.trim_end_matches(".exe").to_owned(),
                    });
                Browser {
                    key: key.clone(),
                    name,
                    icon: self.icons.get(key).map(|image| image.image.clone()),
                }
            })
            .collect();
        let selected = browsers
            .iter()
            .position(|b| self.web_browser.as_ref() == Some(&b.key));
        let options = std::iter::once((None, text(locale, "history.allBrowsers"))).chain(
            browsers
                .iter()
                .enumerate()
                .map(|(i, b)| (Some(i), b.name.clone())),
        );
        let choices = browsers.clone();
        let view = cx.weak_entity();
        let picker = quietpro::Dropdown::new(
            "history-web-browser",
            text(locale, "history.selectBrowser"),
            options,
            selected,
            colors,
            move |index, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    let browser = index.map(|i| choices[i].key.clone());
                    if this.web_browser != browser {
                        this.detail_load.cancel();
                        this.web_browser = browser;
                        this.distribution_scroll.set_offset(Default::default());
                        cx.notify();
                    }
                });
            },
        )
        .with_leading_icons(selected.is_some(), move |index| {
            browser_icons(&browsers, index, colors, scale)
        })
        .trigger_size(quietpro::ControlSize::Medium.scaled(scale))
        .with_tooltip();
        Some(
            div()
                .flex_none()
                .mr(px(4. * scale))
                .child(picker)
                .into_any_element(),
        )
    }
}

fn browser_icons(
    browsers: &[Browser],
    selected: Option<usize>,
    colors: Palette,
    scale: f32,
) -> AnyElement {
    let size = quietpro::UNFRAMED_APP_ICON_SIZE * scale;
    let icon = |index: usize| {
        let b = &browsers[index];
        quietpro::unframed_app_icon(
            ("history-browser-icon", index),
            b.name.clone(),
            b.icon.clone(),
            quietpro::Icon::Globe,
            colors,
        )
        .size(px(size))
    };
    if let Some(index) = selected {
        return icon(index).into_any_element();
    }
    let count = browsers.len().min(3);
    let step = size / 2.;
    div()
        .relative()
        .flex_none()
        .w(px(size + step * (count - 1) as f32))
        .h(px(size))
        .children((0..count).rev().map(|i| {
            div()
                .absolute()
                .left(px(i as f32 * step - scale))
                .top(px(-scale))
                .size(px(size + 2. * scale))
                .rounded_full()
                .bg(colors.panel)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(i))
        }))
        .into_any_element()
}
