#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub enum CurrentActivity {
    Waiting,
    Unavailable,
    Paused,
    Inactive,
    Recording {
        app_name: Option<String>,
        sustained: bool,
    },
}
