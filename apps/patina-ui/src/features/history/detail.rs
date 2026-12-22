use super::*;
use gpui_kit::base::TestSupportExt;
use quietpro::{Icon, IconControl};

impl DetailHost for History {
    fn detail_load(&mut self) -> &mut DetailLoad {
        &mut self.detail_load
    }

    fn detail_source(&self, key: &str, _: &App) -> Option<DetailSource> {
        if self.by_category
            || self.detail.is_some()
            || self.quick_edit.is_some()
            || self.overlay.is_some()
        {
            return None;
        }
        let day = if self.by_web {
            self.web_data.as_ref()?
        } else {
            self.data.as_ref()?
        };
        let (_, name, _) = day.apps.iter().find(|app| app.0 == key)?;
        Some(DetailSource {
            client: self.client.clone(),
            date: self.presented_date(),
            name: name.clone(),
            web: self.by_web,
            icon: self
                .icons
                .get(key)
                .map(|icon| (icon.image.clone(), icon.color)),
        })
    }

    fn show_detail(
        &mut self,
        _: &str,
        view: Entity<History>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.read = None;
        self.detail_trigger = win.focused(cx);
        win.focus(&self.detail_focus, cx);
        self.detail = Some(view);
        cx.notify();
    }
}

impl History {
    pub(super) fn with_target_icon(mut self, icon: Option<(Arc<Image>, Option<u32>)>) -> Self {
        if let (Some((key, _)), Some((image, color))) = (&self.target, icon) {
            self.icons.insert(
                key.clone(),
                HistoryIcon {
                    image,
                    color,
                    source: None,
                },
            );
        }
        self
    }

    pub(crate) fn detail_dialog(
        content: Entity<Self>,
        focus: &FocusHandle,
        close_label: String,
        colors: quietpro::Palette,
        close: impl Fn(&mut Window, &mut App) + 'static,
        window: &Window,
        cx: &mut App,
    ) -> quietpro::ModalDialog {
        let title = content.read(cx).title();
        let close = std::rc::Rc::new(close);
        let button = close.clone();
        let layout = crate::windows::main::MainLayout::for_window(window);
        let scale = layout.scale;
        let inset = px(quietpro::CONTENT_INSET * scale + 1.);
        let content = if layout.maximized && window.viewport_size().height < px(420. * scale) {
            div()
                .id("app-detail-scroll")
                .min_h_0()
                .overflow_y_scroll()
                .child(content)
                .into_any_element()
        } else {
            content.into_any_element()
        };
        let popup = quietpro::scaled_dialog_surface(colors, window.viewport_size(), scale)
            .id("app-detail-popup")
            .relative()
            .w(
                (window.viewport_size().width - px(quietpro::DIALOG_WINDOW_MARGIN * 2. * scale))
                    .min(px(800. * scale)),
            )
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .child(content)
            .child(
                div().absolute().top(inset).right(inset).child(
                    quietpro::IconControl::new("close-detail", close_label, quietpro::Icon::X)
                        .scaled(scale)
                        .action(colors, move |_, win, cx| button(win, cx)),
                ),
            );
        quietpro::modal_dialog(
            title,
            focus.clone(),
            popup.test_support(),
            move |win, cx| {
                close(win, cx);
            },
            cx,
        )
    }

    pub(super) fn render_detail(
        &self,
        key: &str,
        name: &str,
        colors: Palette,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let scale = self.layout_scale;
        let locale = self.client.locale.get();
        let tr = |key| text(locale, key);
        let icon_size = px(if self.web { 20. } else { 22. }) * scale;
        let icon = self.icons.get(key).map_or_else(
            || {
                quietpro::glyph(
                    if self.web {
                        Icon::Globe
                    } else {
                        Icon::AppWindow
                    },
                    colors.secondary,
                )
                .size(icon_size)
                .into_any_element()
            },
            |icon| img(icon.image.clone()).size(icon_size).into_any_element(),
        );
        let mut timeline_section = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(CARD_TITLE_GAP * scale))
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_none()
                    .h(px(32. * scale))
                    .mr(px(44. * scale))
                    .min_w_0()
                    .child(div().size(icon_size).flex_none().child(icon))
                    .child(
                        heading(name.to_owned())
                            .text_size(px(16. * scale))
                            .test_support()
                            .ml(px(if self.web { 12. } else { 8. }) * scale)
                            .min_w_0()
                            .truncate()
                            .when(!self.web, |title| {
                                title
                                    .text_size(px(18. * scale))
                                    .line_height(px(24. * scale))
                            }),
                    )
                    .children(
                        self.app_usage()
                            .map(|usage| usage.render(locale, colors, scale)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .when(
                        crate::windows::main::MainLayout::for_window(win).maximized,
                        |row| row.flex_wrap().gap_y(px(8. * scale)),
                    )
                    .children(
                        self.data
                            .as_ref()
                            .map(|day| self.zoom_controls(day, colors, win, cx)),
                    )
                    .child(div().flex_1())
                    .child(self.scaled_date_controls(&self.date_trigger, colors, scale, win, cx)),
            );
        if self.calendar.is_some() {
            timeline_section = timeline_section.child(self.calendar_popup(colors, win, cx));
        }
        let mut track = div()
            .id("detail-timeline-track")
            .accessibility_id("detail-timeline-track")
            .role(Role::Group)
            .aria_label(tr("history.horizontalTimeline.ariaLabel"))
            .relative()
            .h(px(48. * scale))
            .w_full()
            .flex_none()
            .rounded(px(12.))
            .border_1()
            .border_color(colors.border)
            .bg(colors.canvas)
            .focus_visible(move |s| s.border_color(colors.secondary));
        let mut groups = Vec::new();
        let mut ticks = None;
        if let Some(day) = &self.data {
            let (left, right) = self.viewport(day);
            let minimum = self.minimum.unwrap_or(day.minimum_seconds);
            groups = records::groups_in_range(day, minimum * 1000, (left, right));
            let visible: HashSet<_> = groups.iter().map(|group| group.id).collect();
            let fragments = day
                .records
                .iter()
                .filter(|r| visible.contains(&r.group_id))
                .collect();
            let segments =
                timeline::merged_lane_records(fragments, (left, right), day.timeline_merge_gap_ms);
            for (index, record) in segments.iter().enumerate() {
                let start = record.start;
                let end = record.end;
                let elapsed = duration(record.group_duration);
                let description = format!(
                    "{} ･ {}–{} ･ {elapsed}",
                    record.name,
                    stamp(start, "%H:%M:%S"),
                    stamp(end, "%H:%M:%S")
                );
                let color = quietpro::activity_display_color(
                    self.source_color(day, &record.key, false),
                    colors.canvas,
                    self.client.dark(win),
                );
                track = track.child(quietpro::with_text_tooltip(
                    div()
                        .id(("detail-segment", index))
                        .role(Role::Label)
                        .aria_label(description.clone())
                        .absolute()
                        .top(px(8. * scale))
                        .bottom(px(8. * scale))
                        .left(relative((start - left) as f32 / (right - left) as f32))
                        .w(relative((end - start) as f32 / (right - left) as f32))
                        .min_w(px(1.))
                        .rounded(px(2.))
                        .bg(color),
                    description,
                    colors,
                ));
            }
            track = self.interactive_timeline(track, left, right, cx);
            ticks = Some(
                timeline::ticks(day, left, right, colors, scale)
                    .id("detail-timeline-axis")
                    .role(Role::Group)
                    .aria_label(timeline::time_range_label(day, left, right)),
            );
        }
        let timeline_section = timeline_section.child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(8. * scale))
                .py(px(12. * scale))
                .border_y_1()
                .border_color(colors.border)
                .child(track.test_support())
                .child(
                    div()
                        .flex_none()
                        .h(px(timeline::TICK_HEIGHT * scale))
                        .children(ticks),
                ),
        );
        quietpro::scaled_page(colors, scale)
            .p_0()
            .min_h_0()
            .flex_initial()
            .child(timeline_section)
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_none()
                    .min_h(px(quietpro::ICON_CONTROL_SIZE * scale))
                    .justify_between()
                    .gap(px(12. * scale))
                    .child(heading(tr("destinationDetail.records")).text_size(px(16. * scale)))
                    .children(
                        self.minimum
                            .map(|minimum| self.detail_minimum(minimum, colors, cx)),
                    ),
            )
            .child(self.detail_records(groups, colors, cx).test_support())
    }

    fn detail_minimum(
        &self,
        minimum: i64,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let scale = self.layout_scale;
        let tr = |key| text(self.client.locale.get(), key);
        let mut filter = div()
            .id("detail-minimum-duration")
            .role(Role::Group)
            .aria_label(tr("destinationDetail.minimumDuration"))
            .flex()
            .items_center()
            .gap(px(4. * scale));
        for (direction, id, label_key, icon) in [
            (
                -1,
                "detail-min-less",
                "accessibility.history.decreaseMinDuration",
                Icon::Minus,
            ),
            (
                1,
                "detail-min-more",
                "accessibility.history.increaseMinDuration",
                Icon::Plus,
            ),
        ] {
            filter = filter.child(
                IconControl::new(id, tr(label_key), icon)
                    .scaled(scale)
                    .disabled(
                        self.writing_minimum || !(0..=600).contains(&(minimum + direction * 60)),
                    )
                    .action(
                        colors,
                        cx.listener(move |this, _, _, cx| {
                            this.change_minimum(minimum + direction * 60, cx)
                        }),
                    ),
            );
            if direction < 0 {
                filter = filter.child(
                    label(format!("{} min", minimum / 60))
                        .text_size(px(12. * scale))
                        .font_weight(FontWeight::MEDIUM),
                );
            }
        }
        filter
    }
}
