//! Quiet Pro controls shared by Patina's native views.
use gpui_kit::{Rgba, prelude::*, px};

mod activity_color;
mod continuous_corner;
mod controls;
mod superellipse;
mod theme;
mod typography;

pub use activity_color::activity_display_color;
pub use continuous_corner::{continuous_corner_fill, continuous_corner_layer};
pub use controls::app_icon::{
    UNFRAMED_APP_ICON_SIZE, app_icon_frame, unframed_app_icon, unframed_app_icon_button,
};
pub use controls::dialog::{
    DIALOG_FRAME_INSET, DIALOG_WINDOW_MARGIN, ModalDialog, dialog_actions, dialog_backdrop,
    dialog_surface, modal_dialog, scaled_dialog_actions, scaled_dialog_surface,
};
pub use controls::distribution::{
    DISTRIBUTION_ROW_HEIGHT, DistributionValue, distribution_row, duration_share,
    scaled_distribution_row,
};
pub use controls::donut::{DONUT_COMPACT_SIZE, DONUT_SIZE, DonutChart, DonutSlice};
pub use controls::dot_pattern::dot_pattern;
pub use controls::dropdown::Dropdown;
pub use controls::heatmap::{HeatmapCell, HeatmapLayout, heatmap_layout};
pub use controls::hourly_chart::{HourlyBar, HourlyChart, HourlySegment};
pub use controls::icon_control::{ICON_CONTROL_SIZE, IconControl};
pub use controls::metric_group::MetricGroup;
pub use controls::scrollbar::VerticalScrollbar;
pub use controls::search_input::{
    scaled_search_input, scaled_search_input_frame, search_input, search_input_frame,
};
pub use controls::segmented::{
    SegmentSelection, medium_segmented_width, page_tabs, scaled_medium_segmented_width,
    scaled_page_tabs, section_rail, segmented, segmented_with_medium_labels,
};
pub use controls::slide_switch::{
    scaled_slide_switch, scaled_switch_control, slide_switch, switch_control,
};
pub use controls::slider::{scaled_value_slider, value_slider};
pub use controls::text_button::{
    ButtonSizeExt, scaled_text_button, scaled_text_button_with_icon,
    scaled_text_button_with_radius, text_button, text_button_with_icon, text_button_with_radius,
};
pub use controls::text_input::TextInput;
pub use controls::timeline::{TimelineOverview, TimelineSegment};
pub use controls::toast::toast_surface;
pub use controls::tooltip::{TextTooltip, tooltip_surface, with_text_tooltip};
pub use controls::trend_chart::{TrendChart, TrendSeries, TrendTooltip, TrendTooltipRow};
pub use controls::{ControlSize, ScaledControlSize};
pub use superellipse::superellipse_layer;
pub use theme::{Palette, ThemePreset};
pub use typography::init_fonts;

pub use gpui_kit::assets::IconName as Icon;

gpui_kit::assets::icon_assets!(
    pub QuietProAssets,
    [
        SunMoon,
        MoonStar,
        Sunrise,
        Sunset,
        Moon,
        Globe,
        House,
        AlarmClock,
        Play,
        Pause,
        Square,
        Bell,
        BellRing,
        ToolCase,
        Store,
        ToggleLeft,
        ToggleRight,
        Tags,
        TagPlus,
        ZoomIn,
        Expand,
        Settings,
        Settings2,
        SlidersHorizontal,
        Info,
        AppWindow,
        PencilLine,
        Palette,
        Type,
        EyeOff,
        Ban,
        CircleSlash,
        CircleArrowUp,
        ListX,
        ListPlus,
        Captions,
        CaptionsOff,
        Pipette,
        Search,
        Funnel,
        ArrowDownWideNarrow,
        Check,
        Shapes,
        ChartSpline,
        Clock,
        CalendarClock,
        Menu,
        Layers,
        Maximize2,
        Minimize2,
        Minus,
        Plus,
        TrendingUp,
        TrendingDown,
        Monitor,
        Pin,
        SquareArrowOutUpRight,
        Copy,
        X,
        ChevronDown,
        ChevronUp,
        ChevronLeft,
        ChevronRight,
        MousePointerClick,
        Server,
        Database,
        Dices,
        Eye,
        RefreshCw,
        FolderOpen,
        FolderPen,
        Trash,
        BrushCleaning,
        RotateCcw,
        FileText,
        MessageSquare,
        Rose,
        EllipsisVertical,
        UserRound,
        LogOut,
        Lock
    ]
);

pub fn glyph(icon: Icon, color: Rgba) -> gpui_kit::Svg {
    gpui_kit::svg()
        .path(icon.path())
        .flex_none()
        .size(px(14.))
        .text_color(color)
}

pub fn caption(label: impl Into<gpui_kit::SharedString>, colors: Palette) -> gpui_kit::Div {
    gpui_kit::div()
        .text_size(px(12.))
        .text_color(colors.secondary)
        .child(label.into())
}

pub fn badge(label: impl Into<gpui_kit::SharedString>, colors: Palette) -> gpui_kit::Div {
    caption(label, colors)
        .h(px(20.))
        .px(px(8.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(colors.border)
        .bg(colors.canvas)
        .line_height(px(16.))
        .font_weight(REGULAR_TEXT_WEIGHT)
        .whitespace_nowrap()
}

mod layout;
pub use controls::calendar::{
    CalendarDayState, calendar_arrow_frame, calendar_caption, calendar_controls, calendar_day,
    calendar_month_header, calendar_range_cell, calendar_surface, calendar_trigger, calendar_week,
    calendar_weekdays, scaled_calendar_arrow_frame, scaled_calendar_caption,
    scaled_calendar_controls, scaled_calendar_day, scaled_calendar_month_header,
    scaled_calendar_range_cell, scaled_calendar_surface, scaled_calendar_trigger,
    scaled_calendar_week, scaled_calendar_weekdays,
};
pub use controls::checkbox::{checkbox, field_row, scaled_checkbox, scaled_field_row};
pub use controls::choice_card::{
    choice_card, choice_entry, choice_swatches, inline_choice_entry, object_list_item,
    scaled_choice_card, scaled_choice_entry, scaled_choice_swatches, scaled_inline_choice_entry,
    scaled_object_list_item,
};
pub use controls::color_picker::{
    HUE_STRIP_INSET, color_picker_surface, color_plane, color_swatch_button, hue_strip,
    scaled_color_picker_surface, scaled_color_plane, scaled_color_swatch_button, scaled_hue_strip,
};
pub use controls::context_menu::{
    MENU_FRAME_INSET, menu_item, menu_item_frame, menu_surface, menu_width, scaled_menu_item,
    scaled_menu_item_frame, scaled_menu_surface, scaled_menu_width,
};
pub use controls::form::{
    divider_color, line_above, scaled_settings_row, scaled_settings_row_label,
    scaled_settings_rows_card, scaled_settings_title, section_rule, settings_row,
    settings_row_label, settings_rows_card, settings_title, vertical_divider,
};
pub use controls::navigation_item::{NavigationItemState, navigation_item};
pub use layout::*;

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::AssetSource;

    #[test]
    fn plugin_icons_are_available_in_the_standard_assets() {
        for icon in [Icon::ToolCase, Icon::Store] {
            let path = icon.path();
            let paths = QuietProAssets.list(&path).unwrap();
            assert_eq!(paths.as_slice(), std::slice::from_ref(&path));
            let data = QuietProAssets.load(&path).unwrap().unwrap();
            assert!(data.starts_with(b"<svg"));
        }
    }
}
