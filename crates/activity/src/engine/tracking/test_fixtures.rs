use crate::data::tracking_runtime::TrackingRuntimeDataStore;
use crate::platform::windows::foreground::WindowInfo;
use sqlx::SqlitePool;

pub(super) fn make_window(overrides: &[(&str, &str)]) -> WindowInfo {
    let mut window = WindowInfo {
        hwnd: "0x100".into(),
        root_owner_hwnd: "0x100".into(),
        process_id: 123,
        window_class: "Chrome_WidgetWin_1".into(),
        title: "Window".into(),
        exe_name: "QQ.exe".into(),
        process_path: r"C:\Program Files\QQ\QQ.exe".into(),
        app_user_model_id: String::new(),
        is_afk: false,
        idle_time_ms: 0,
    };

    for (key, value) in overrides {
        match *key {
            "hwnd" => window.hwnd = (*value).into(),
            "root_owner_hwnd" => window.root_owner_hwnd = (*value).into(),
            "process_id" => window.process_id = value.parse().unwrap(),
            "window_class" => window.window_class = (*value).into(),
            "title" => window.title = (*value).into(),
            "exe_name" => window.exe_name = (*value).into(),
            "process_path" => window.process_path = (*value).into(),
            "is_afk" => window.is_afk = *value == "true",
            "idle_time_ms" => window.idle_time_ms = value.parse().unwrap(),
            _ => {}
        }
    }

    window
}

pub(super) use crate::data::baseline_test_pool as setup_test_db;

pub(super) fn data_store(pool: &SqlitePool) -> TrackingRuntimeDataStore {
    TrackingRuntimeDataStore::new(pool.clone())
}
