use crate::domain::settings::RemoteStatusBridgeSettings;
use crate::engine::tracking::runtime_snapshot::TrackingRuntimeSnapshot;
use crc32fast::Hasher as Crc32Hasher;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::hash_map::DefaultHasher;
use std::future::Future;
use std::hash::{Hash, Hasher};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::Mutex;
use tokio::sync::watch;
use tokio::time::{interval, sleep, Duration, Instant, MissedTickBehavior};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{Error as WsError, Message},
};

const HEARTBEAT_INTERVAL_SECS: u64 = 60;
const AUTH_TIMEOUT_SECS: u64 = 5;
const RECONNECT_BACKOFF_SECS: [u64; 5] = [1, 2, 5, 10, 30];

pub type RemoteStatusStoreFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

pub trait RemoteStatusBridgeStore: Send + Sync {
    fn snapshot(&self) -> Option<TrackingRuntimeSnapshot>;
    fn load_icon<'a>(&'a self, exe_name: &'a str) -> RemoteStatusStoreFuture<'a, Option<String>>;
}

#[derive(Debug)]
pub struct RemoteStatusBridgeRuntimeState {
    inner: Mutex<RemoteStatusBridgeRuntimeInner>,
    wake_rx: watch::Receiver<u64>,
    shutdown_tx: watch::Sender<u64>,
}

#[derive(Debug, Default)]
struct RemoteStatusBridgeRuntimeInner {
    settings: RemoteStatusBridgeSettings,
    task: Option<tokio::task::JoinHandle<()>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Presence {
    Active,
    Afk,
}

struct OutboundSnapshot {
    machine_id: String,
    sample: SampledAppStatus,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SampledAppStatus {
    sampled_at_ms: i64,
    presence: Presence,
    app_name: String,
    icon_hash: String,
    icon_data: Option<String>,
}

impl RemoteStatusBridgeRuntimeState {
    pub fn new(wake_rx: watch::Receiver<u64>) -> Self {
        let (shutdown_tx, _) = watch::channel(0);
        Self {
            inner: Mutex::new(RemoteStatusBridgeRuntimeInner::default()),
            wake_rx,
            shutdown_tx,
        }
    }

    pub fn update(
        &self,

        store: Arc<dyn RemoteStatusBridgeStore>,
        settings: RemoteStatusBridgeSettings,
    ) {
        let mut inner = lock_inner(&self.inner);
        let should_restart = inner.settings != settings;

        if should_restart {
            if let Some(task) = inner.task.take() {
                task.abort();
            }
            signal_watch(&self.shutdown_tx);
        }

        if settings.enabled && (should_restart || inner.task.is_none()) {
            inner.task = Some(spawn_runtime_task(
                store,
                settings.clone(),
                self.wake_rx.clone(),
                self.shutdown_tx.subscribe(),
            ));
        }

        inner.settings = settings;
    }
}

fn spawn_runtime_task(
    store: Arc<dyn RemoteStatusBridgeStore>,
    settings: RemoteStatusBridgeSettings,
    wake_rx: watch::Receiver<u64>,
    shutdown_rx: watch::Receiver<u64>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut attempt = 0_usize;
        loop {
            let result = run_connection(
                Arc::clone(&store),
                settings.clone(),
                wake_rx.clone(),
                shutdown_rx.clone(),
            )
            .await;

            match result {
                Ok(()) => return,
                Err(error) => {
                    eprintln!("[remote-status-bridge] connection ended: {error}");
                }
            }

            let Some(backoff_secs) = RECONNECT_BACKOFF_SECS
                .get(attempt)
                .copied()
                .or_else(|| RECONNECT_BACKOFF_SECS.last().copied())
            else {
                return;
            };
            attempt = (attempt + 1).min(RECONNECT_BACKOFF_SECS.len().saturating_sub(1));
            let jitter_ms = now_ms() % 500;

            let delay = sleep(Duration::from_secs(backoff_secs) + Duration::from_millis(jitter_ms));
            tokio::pin!(delay);
            let mut local_shutdown_rx = shutdown_rx.clone();
            tokio::select! {
                _ = &mut delay => {}
                _ = local_shutdown_rx.changed() => return,
            }
        }
    })
}

async fn run_connection(
    store: Arc<dyn RemoteStatusBridgeStore>,
    settings: RemoteStatusBridgeSettings,
    mut wake_rx: watch::Receiver<u64>,
    mut shutdown_rx: watch::Receiver<u64>,
) -> Result<(), String> {
    let (stream, _) = connect_async(&settings.url)
        .await
        .map_err(|error| format!("failed to connect worker websocket: {error}"))?;
    let (mut sink, mut socket_stream) = stream.split();

    send_text(
        &mut sink,
        json!({
            "type": "auth",
            "token": settings.token,
        })
        .to_string(),
    )
    .await?;

    let auth_deadline = Instant::now() + Duration::from_secs(AUTH_TIMEOUT_SECS);
    let mut pending_sample = sample_app_status(store.as_ref()).await.ok();
    loop {
        let timeout_sleep = sleep_until_deadline(auth_deadline);
        tokio::pin!(timeout_sleep);
        tokio::select! {
            _ = shutdown_rx.changed() => return Ok(()),
            _ = wake_rx.changed() => {
                pending_sample = sample_app_status(store.as_ref()).await.ok();
            }
            _ = &mut timeout_sleep => return Err("worker auth timed out".to_string()),
            next = socket_stream.next() => {
                let Some(next) = next else {
                    return Err("worker closed before auth response".to_string());
                };
                let message = next.map_err(|error| format!("worker auth read failed: {error}"))?;
                if message.is_close() {
                    return Err("worker closed during auth".to_string());
                }
                match parse_message_type(&message)?.as_deref() {
                    Some("auth-ok") => break,
                    Some("auth-failed") => return Err("worker rejected auth token".to_string()),
                    Some("unsupported-version") => return Err("worker rejected protocol version".to_string()),
                    Some("ping") => {
                        send_text(&mut sink, json!({ "type": "pong" }).to_string()).await?;
                    }
                    _ => {}
                }
            }
        }
    }

    let mut heartbeat = interval(Duration::from_secs(HEARTBEAT_INTERVAL_SECS));
    heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
    heartbeat.tick().await;

    let initial_sample = match pending_sample.take() {
        Some(sample) => sample,
        None => sample_app_status(store.as_ref()).await?,
    };
    let initial_snapshot = outbound_snapshot(&settings.machine_id, initial_sample, true);
    let mut last_sent_identity = sample_change_key(&initial_snapshot.sample);
    send_snapshot(&mut sink, initial_snapshot).await?;

    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => return Ok(()),
            _ = wake_rx.changed() => {
                let next_snapshot = build_snapshot_for_change(

                    store.as_ref(),
                    &settings.machine_id,
                    Some(&last_sent_identity),
                )
                .await?;
                if let Some(snapshot) = next_snapshot {
                    last_sent_identity = sample_change_key(&snapshot.sample);
                    send_snapshot(&mut sink, snapshot).await?;
                }
            }
            _ = heartbeat.tick() => {
                let heartbeat_snapshot = build_snapshot_for_heartbeat(

                    store.as_ref(),
                    &settings.machine_id,
                    &last_sent_identity,
                ).await?;
                last_sent_identity = sample_change_key(&heartbeat_snapshot.sample);
                send_snapshot(&mut sink, heartbeat_snapshot).await?;
            }
            next = socket_stream.next() => {
                let Some(next) = next else {
                    return Err("worker connection closed".to_string());
                };
                let message = next.map_err(|error| format!("worker read failed: {error}"))?;
                if message.is_close() {
                    return Err("worker closed websocket".to_string());
                }
                if matches!(parse_message_type(&message)?.as_deref(), Some("ping")) {
                    send_text(&mut sink, json!({ "type": "pong" }).to_string()).await?;
                }
            }
        }
    }
}

async fn build_snapshot_for_change(
    store: &dyn RemoteStatusBridgeStore,
    machine_id: &str,
    last_sent_key: Option<&SnapshotChangeKey>,
) -> Result<Option<OutboundSnapshot>, String> {
    let sample = sample_app_status(store).await?;
    let sample_key = sample_change_key(&sample);
    if last_sent_key == Some(&sample_key) {
        return Ok(None);
    }

    let snapshot = outbound_snapshot(
        machine_id,
        sample,
        should_include_icon_data(last_sent_key, &sample_key),
    );
    Ok(Some(snapshot))
}

async fn build_snapshot_for_heartbeat(
    store: &dyn RemoteStatusBridgeStore,
    machine_id: &str,
    last_sent_key: &SnapshotChangeKey,
) -> Result<OutboundSnapshot, String> {
    let sample = sample_app_status(store).await?;
    let sample_key = sample_change_key(&sample);
    Ok(outbound_snapshot(
        machine_id,
        sample,
        should_include_icon_data(Some(last_sent_key), &sample_key),
    ))
}

async fn sample_app_status(
    store: &dyn RemoteStatusBridgeStore,
) -> Result<SampledAppStatus, String> {
    let runtime_snapshot = store
        .snapshot()
        .ok_or_else(|| "tracking runtime snapshot is not ready".to_string())?;

    let app_name = runtime_snapshot
        .active_session
        .as_ref()
        .filter(|session| {
            session
                .exe_name
                .eq_ignore_ascii_case(&runtime_snapshot.window.exe_name)
        })
        .map(|session| session.app_name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or(&runtime_snapshot.window.exe_name)
        .to_owned();
    let icon_data = load_icon_for_exe(store, &runtime_snapshot.window.exe_name).await;
    let icon_hash = compute_icon_hash(icon_data.as_deref());

    Ok(SampledAppStatus {
        sampled_at_ms: runtime_snapshot.sampled_at_ms,
        presence: if runtime_snapshot.status.is_tracking_active {
            Presence::Active
        } else {
            Presence::Afk
        },
        app_name,
        icon_hash,
        icon_data,
    })
}

fn outbound_snapshot(
    machine_id: &str,
    mut sample: SampledAppStatus,
    include_icon_data: bool,
) -> OutboundSnapshot {
    if !include_icon_data {
        sample.icon_data = None;
    }
    OutboundSnapshot {
        machine_id: machine_id.to_string(),
        sample,
    }
}

fn sample_change_key(sample: &SampledAppStatus) -> SnapshotChangeKey {
    SnapshotChangeKey {
        presence: sample.presence,
        app_name: sample.app_name.clone(),
        icon_hash: sample.icon_hash.clone(),
    }
}

async fn load_icon_for_exe(store: &dyn RemoteStatusBridgeStore, exe_name: &str) -> Option<String> {
    store.load_icon(exe_name).await.ok().flatten()
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SnapshotChangeKey {
    presence: Presence,
    app_name: String,
    icon_hash: String,
}

fn should_include_icon_data(
    last_sent_key: Option<&SnapshotChangeKey>,
    sample_key: &SnapshotChangeKey,
) -> bool {
    last_sent_key
        .map(|identity| identity.icon_hash != sample_key.icon_hash)
        .unwrap_or(true)
}

fn compute_icon_hash(icon_data: Option<&str>) -> String {
    let Some(icon_data) = icon_data else {
        return "png:none".to_string();
    };
    let mut hasher = Crc32Hasher::new();
    hasher.update(icon_data.as_bytes());
    format!("png:{:08x}", hasher.finalize())
}

fn snapshot_payload(snapshot: OutboundSnapshot) -> Value {
    let sample = snapshot.sample;
    json!({
        "type": "snapshot",
        "version": 1,
        "machineId": snapshot.machine_id,
        "sampledAtMs": sample.sampled_at_ms,
        "presence": sample.presence,
        "appName": sample.app_name,
        "iconHash": sample.icon_hash,
        "iconData": sample.icon_data,
    })
}

async fn send_snapshot<S>(sink: &mut S, snapshot: OutboundSnapshot) -> Result<(), String>
where
    S: futures_util::Sink<Message, Error = WsError> + Unpin,
{
    send_text(sink, snapshot_payload(snapshot).to_string()).await
}

async fn send_text<S>(sink: &mut S, text: String) -> Result<(), String>
where
    S: futures_util::Sink<Message, Error = WsError> + Unpin,
{
    sink.send(Message::Text(text.into()))
        .await
        .map_err(|error| format!("worker send failed: {error}"))
}

fn parse_message_type(message: &Message) -> Result<Option<String>, String> {
    let text = match message.to_text() {
        Ok(text) => text,
        Err(_) => return Ok(None),
    };
    let payload = serde_json::from_str::<Value>(text)
        .map_err(|error| format!("invalid worker json message: {error}"))?;
    Ok(payload
        .get("type")
        .and_then(Value::as_str)
        .map(str::to_string))
}

pub(crate) fn generate_machine_id() -> String {
    let mut hasher = DefaultHasher::new();
    std::env::var("COMPUTERNAME")
        .unwrap_or_default()
        .hash(&mut hasher);
    std::process::id().hash(&mut hasher);
    now_ms().hash(&mut hasher);
    format!("machine-{:016x}", hasher.finish())
}

fn now_ms() -> u64 {
    crate::platform::clock::unix_timestamp_millis_u64()
}

fn signal_watch(sender: &watch::Sender<u64>) {
    sender.send_modify(|generation| {
        *generation = generation.wrapping_add(1);
    });
}

fn sleep_until_deadline(deadline: Instant) -> tokio::time::Sleep {
    tokio::time::sleep_until(deadline)
}

fn lock_inner<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_icon_hash_changes_when_value_changes() {
        assert_eq!(
            compute_icon_hash(Some("abc")),
            compute_icon_hash(Some("abc"))
        );
        assert_ne!(
            compute_icon_hash(Some("abc")),
            compute_icon_hash(Some("def"))
        );
        assert_eq!(compute_icon_hash(None), "png:none");
    }

    #[test]
    fn snapshot_change_key_only_tracks_presence_app_and_icon() {
        let sample = SampledAppStatus {
            sampled_at_ms: 1,
            presence: Presence::Active,
            app_name: "Code".into(),
            icon_hash: "png:1".into(),
            icon_data: None,
        };
        assert_eq!(
            sample_change_key(&sample),
            SnapshotChangeKey {
                presence: Presence::Active,
                app_name: "Code".into(),
                icon_hash: "png:1".into(),
            }
        );
    }

    #[test]
    fn snapshot_matches_the_worker_contract_and_never_omits_icon_data() {
        let expected: Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/remote-status-bridge-worker/fixtures/snapshot-v1.json"
        )))
        .unwrap();
        let mut sample = SampledAppStatus {
            sampled_at_ms: 1_781_680_000_000,
            presence: Presence::Active,
            app_name: "Reader".into(),
            icon_hash: compute_icon_hash(None),
            icon_data: None,
        };
        let emit = |s, first| snapshot_payload(outbound_snapshot("machine-example", s, first));
        assert_eq!(emit(sample.clone(), true), expected);
        sample.presence = Presence::Afk;
        sample.icon_data = Some("data:image/png;base64,AA==".into());
        sample.icon_hash = compute_icon_hash(sample.icon_data.as_deref());
        let mut first = emit(sample.clone(), true);
        assert_eq!(first["presence"], "afk");
        assert_eq!(first["iconData"], "data:image/png;base64,AA==");
        first["iconData"] = Value::Null;
        assert_eq!(emit(sample, false), first);
    }

    #[test]
    fn icon_data_only_repeats_when_icon_hash_changes() {
        let previous = SnapshotChangeKey {
            presence: Presence::Active,
            app_name: "Code".into(),
            icon_hash: "png:1".into(),
        };
        let same = SnapshotChangeKey {
            presence: Presence::Afk,
            app_name: "Code".into(),
            icon_hash: "png:1".into(),
        };
        let changed = SnapshotChangeKey {
            presence: Presence::Afk,
            app_name: "Code".into(),
            icon_hash: "png:2".into(),
        };

        assert!(!should_include_icon_data(Some(&previous), &same));
        assert!(should_include_icon_data(Some(&previous), &changed));
        assert!(should_include_icon_data(None, &same));
    }
}
