#![cfg_attr(not(any(test, target_arch = "wasm32")), allow(dead_code))]

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[cfg(target_arch = "wasm32")]
mod cloudflare;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
enum Presence {
    Active,
    Afk,
    Offline,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct MachineStatus {
    machine_id: String,
    sampled_at_ms: i64,
    presence: Presence,
    app_name: String,
    icon_hash: String,
    icon_data: Option<String>,
    last_received_at_ms: i64,
}

type MachineStates = BTreeMap<String, MachineStatus>;

fn parse_snapshot(message: &Value, received_at_ms: i64) -> Option<MachineStatus> {
    if message.get("version")?.as_f64()? != 1.0 {
        return None;
    }
    let machine_id = message.get("machineId")?.as_str()?.trim();
    if machine_id.is_empty() {
        return None;
    }
    let icon_data = match message.get("iconData") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_str()?.to_owned()),
    };
    Some(MachineStatus {
        machine_id: machine_id.into(),
        sampled_at_ms: message.get("sampledAtMs")?.as_f64()?.trunc() as i64,
        presence: match message.get("presence")?.as_str()? {
            "active" => Presence::Active,
            "afk" => Presence::Afk,
            _ => return None,
        },
        app_name: message.get("appName")?.as_str()?.into(),
        icon_hash: message.get("iconHash")?.as_str()?.into(),
        icon_data,
        last_received_at_ms: received_at_ms,
    })
}

// Older stored snapshots may pair a new hash with the previous application's bytes.
fn discard_stale_icon(machine: &mut MachineStatus) {
    if let Some(data) = machine.icon_data.as_deref()
        && (data.is_empty()
            || machine.icon_hash != format!("png:{:08x}", crc32fast::hash(data.as_bytes())))
    {
        machine.icon_data = None;
    }
}

fn merge_snapshot(machines: &mut MachineStates, mut incoming: MachineStatus) {
    if incoming.icon_data.is_none()
        && let Some(old) = machines.get(&incoming.machine_id)
        && incoming.icon_hash == old.icon_hash
    {
        incoming.icon_data = old.icon_data.clone();
    }
    discard_stale_icon(&mut incoming);
    machines.insert(incoming.machine_id.clone(), incoming);
}

fn public_machine_states(machines: MachineStates, now_ms: i64) -> Vec<MachineStatus> {
    machines
        .into_values()
        .map(|mut m| {
            discard_stale_icon(&mut m);
            if now_ms.saturating_sub(m.last_received_at_ms) > 180_000 {
                m.presence = Presence::Offline;
            }
            m
        })
        .collect()
}

fn authenticated(expected: &str, message: &Value) -> bool {
    let expected = expected.trim();
    !expected.is_empty()
        && message.get("type").and_then(Value::as_str) == Some("auth")
        && message
            .get("token")
            .and_then(Value::as_str)
            .is_some_and(|s| s.trim() == expected)
}

#[derive(Debug, PartialEq)]
enum SocketAction {
    AcceptAuth,
    RejectAuth,
    Close(u16, &'static str),
    SendPong,
    Ignore,
    StoreSnapshot(MachineStatus),
}

fn handle_socket_message(authorized: bool, token: &str, bytes: &[u8], now_ms: i64) -> SocketAction {
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
        return SocketAction::Close(1003, "invalid json");
    };
    let Some(kind) = value.get("type").and_then(Value::as_str) else {
        return SocketAction::Close(1003, "invalid json");
    };
    if !authorized {
        if kind != "auth" {
            return SocketAction::Close(1008, "auth required");
        }
        return if authenticated(token, &value) {
            SocketAction::AcceptAuth
        } else {
            SocketAction::RejectAuth
        };
    }
    match kind {
        "ping" => SocketAction::SendPong,
        "snapshot" => parse_snapshot(&value, now_ms).map_or(
            SocketAction::Close(1003, "invalid snapshot"),
            SocketAction::StoreSnapshot,
        ),
        _ => SocketAction::Ignore,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn accepts_desktop_v1_after_auth_and_reserves_offline_for_the_receiver() {
        let bytes = include_bytes!("../fixtures/snapshot-v1.json");
        assert_eq!(
            handle_socket_message(false, "sample", bytes, 17),
            SocketAction::Close(1008, "auth required")
        );
        let SocketAction::StoreSnapshot(state) = handle_socket_message(true, "", bytes, 17) else {
            panic!("desktop snapshot rejected");
        };
        assert_eq!(state.last_received_at_ms, 17);
        assert_eq!(state.presence, Presence::Active);
        let mut input: Value = serde_json::from_slice(bytes).unwrap();
        input.as_object_mut().unwrap().remove("iconData");
        assert_eq!(parse_snapshot(&input, 17), Some(state));
        input["presence"] = json!("offline");
        assert!(parse_snapshot(&input, 17).is_none());
    }

    #[test]
    fn socket_protocol_requires_auth_before_writing_or_ping() {
        assert_eq!(
            handle_socket_message(false, "sample", br#"{"type":"ping"}"#, 0),
            SocketAction::Close(1008, "auth required")
        );
        assert_eq!(
            handle_socket_message(false, "sample", br#"{"type":"auth","token":"invalid"}"#, 0),
            SocketAction::RejectAuth
        );
        assert_eq!(
            handle_socket_message(false, "sample", br#"{"type":"auth","token":"sample"}"#, 0),
            SocketAction::AcceptAuth
        );
        assert_eq!(
            handle_socket_message(true, "", br#"{"type":"ping"}"#, 0),
            SocketAction::SendPong
        );
        assert_eq!(
            handle_socket_message(true, "", br#"{"type":"snapshot"}"#, 0),
            SocketAction::Close(1003, "invalid snapshot")
        );
        assert_eq!(
            handle_socket_message(true, "", &[255], 0),
            SocketAction::Close(1003, "invalid json")
        );
    }

    #[test]
    fn rejects_invalid_auth_and_snapshots() {
        let auth = json!({"type":"auth","token":" sample "});
        assert!(authenticated("sample", &auth));
        assert!(!authenticated("", &json!({"type":"auth","token":""})));
        assert!(!authenticated(
            "sample",
            &json!({"type":"snapshot","token":"sample"})
        ));
        assert!(parse_snapshot(&json!({"version":2}), 0).is_none());
    }
    #[test]
    fn public_icons_follow_machine_and_hash_across_restarts() {
        let mut machines = MachineStates::new();
        let image = "data:image/png;base64,AA==";
        let hash = format!("png:{:08x}", crc32fast::hash(image.as_bytes()));
        let mut frame = json!({"version":1, "machineId":"a","sampledAtMs":0,"presence":"active",
            "appName":"One","iconHash": hash,"iconData":image});
        merge_snapshot(&mut machines, parse_snapshot(&frame, 1).unwrap());
        frame.as_object_mut().unwrap().remove("iconData");
        frame["machineId"] = json!("b");
        merge_snapshot(&mut machines, parse_snapshot(&frame, 2).unwrap());
        frame["machineId"] = json!("a");
        merge_snapshot(&mut machines, parse_snapshot(&frame, 3).unwrap());
        let public = serde_json::to_value(public_machine_states(machines.clone(), 4)).unwrap();
        assert_eq!(public[0]["iconData"], image);
        assert!(public[1]["iconData"].is_null());

        frame["appName"] = json!("Two");
        for next in ["png:none", "png:12345678", ""] {
            frame["iconHash"] = json!(next);
            let mut changed = machines.clone();
            merge_snapshot(&mut changed, parse_snapshot(&frame, 5).unwrap());
            assert!(changed["a"].icon_data.is_none());

            let mut legacy = serde_json::to_value(&machines).unwrap();
            legacy["a"]["iconHash"] = json!(next);
            let mut restored: MachineStates = serde_json::from_value(legacy).unwrap();
            assert!(
                public_machine_states(restored.clone(), 6)[0]
                    .icon_data
                    .is_none()
            );
            frame["iconData"] = Value::Null;
            merge_snapshot(&mut restored, parse_snapshot(&frame, 7).unwrap());
            assert!(restored["a"].icon_data.is_none());
            frame.as_object_mut().unwrap().remove("iconData");
        }
    }

    #[test]
    fn persisted_state_survives_reconnect_and_expires_from_receipt_time() {
        let mut machines = MachineStates::new();
        let mut m = json!({"type":"snapshot","version":1,"machineId":" b ","sampledAtMs":10.9,"presence":"active","appName":"Demo","iconHash":format!("png:{:08x}", crc32fast::hash(b"image")),"iconData":"image"});
        merge_snapshot(&mut machines, parse_snapshot(&m, 1000).unwrap());
        let mut restored: MachineStates =
            serde_json::from_slice(&serde_json::to_vec(&machines).unwrap()).unwrap();
        m["iconData"] = Value::Null;
        m["presence"] = json!("afk");
        merge_snapshot(&mut restored, parse_snapshot(&m, 2000).unwrap());
        assert_eq!(restored["b"].icon_data.as_deref(), Some("image"));
        assert_eq!(restored["b"].sampled_at_ms, 10);
        assert_eq!(
            public_machine_states(restored.clone(), 182000)[0].presence,
            Presence::Afk
        );
        assert_eq!(
            public_machine_states(restored, 182001)[0].presence,
            Presence::Offline
        );
    }
}
