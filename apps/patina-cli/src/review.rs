//! Check the resolved preview as well as the digest of the input plan.
use crate::output;
use patina_cli_protocol::{Error, Reply, VERSION};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

pub fn verify(shown: &[u8], plan: &Value, fresh: Reply) -> Result<Reply, Error> {
    if fresh.protocol != VERSION {
        return Err(Error::Incompatible);
    }
    if let Some(error) = fresh.error {
        return Err(error);
    }
    // Compare exactly what the CLI prints, including field order and future fields.
    let shown = shown
        .strip_suffix(b"\r\n")
        .or_else(|| shown.strip_suffix(b"\n"))
        .unwrap_or(shown);
    if shown != output::json_line(&fresh).as_bytes() {
        return Err(Error::Conflict);
    }
    let data = &fresh.data;
    let digest = data["preview"].as_str().ok_or(Error::InvalidInput)?;
    let items = data["items"].as_array().ok_or(Error::InvalidInput)?;
    let changes = plan["changes"].as_array().ok_or(Error::InvalidInput)?;
    let new = data["new_categories"]
        .as_object()
        .ok_or(Error::InvalidInput)?;
    if digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || data["conflicts"] != 0
        || data["changes_history"] != true
        || !(1..=1000).contains(&items.len())
        || items.len() != changes.len()
    {
        return Err(Error::Conflict);
    }

    let mut seen = HashSet::new();
    let mut targets = HashMap::new();
    for (item, change) in items.iter().zip(changes) {
        let id = item["id"].as_str().ok_or(Error::InvalidInput)?;
        let to = item["to"].as_str().ok_or(Error::InvalidInput)?;
        let label = item["target_name"].as_str().ok_or(Error::InvalidInput)?;
        if item["status"] != "pending"
            || id.is_empty()
            || !seen.insert(id)
            || change["id"] != id
            || !item["name"].is_string()
            || item["from"].as_str().is_none_or(str::is_empty)
            || item["from"] != change["from"]
            || to.is_empty()
            || item["from"] == to
            || targets
                .insert(to, label)
                .is_some_and(|previous| previous != label)
        {
            return Err(Error::Conflict);
        }
        match (&change["to"], &change["create"]) {
            (Value::String(target), Value::Null) if target == to => {}
            (Value::Null, Value::String(name)) if name == label => {}
            _ => return Err(Error::Conflict),
        }
    }
    for (id, label) in new {
        if !targets
            .get(id.as_str())
            .is_some_and(|target| label == *target)
        {
            return Err(Error::Conflict);
        }
    }
    Ok(fresh)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Cli;
    use clap::Parser;
    use patina_cli_protocol::Request;
    use serde_json::json;
    use std::fs;

    fn batch() -> (Value, Reply) {
        let plan = json!({"profile":"P","changes":[
            {"id":"app:reader.exe","from":"other","revision":"1","create":"研读"},
            {"id":"website:docs.example","from":"other","revision":"2","to":"study"}
        ]});
        let reply = Reply::ok(json!({
            "preview":"a".repeat(64), "changes_history":true, "conflicts":0,
            "new_categories":{"reader":"研读"},
            "items":[
                {"id":"app:reader.exe","name":"Reader","from":"other","to":"reader","target_name":"研读","status":"pending"},
                {"id":"website:docs.example","name":"Docs","from":"other","to":"study","target_name":"Study","status":"pending"}
            ]
        }));
        (plan, reply)
    }

    #[test]
    fn reviewed_file_sends_one_read_only_preview_and_never_releases_a_stale_digest() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("plan.json");
        let file = dir.path().join("已审阅 preview.json");
        let (plan, reply) = batch();
        fs::write(&input, plan.to_string()).unwrap();
        let line = output::json_line(&reply);
        let run = |shown: &str| {
            fs::write(&file, shown).unwrap();
            let cli = Cli::try_parse_from([
                "patina",
                "classify",
                "preview",
                "--json",
                "--file",
                input.to_str().unwrap(),
                "--reviewed",
                file.to_str().unwrap(),
            ])
            .unwrap();
            cli.command.execute(|request| {
                let Request::Preview { plan: sent } = request else {
                    panic!("expected preview")
                };
                assert_eq!(sent, plan);
                Ok(batch().1)
            })
        };
        for shown in [
            line.clone(),
            format!("{line}\n"),
            format!("\u{feff}{line}\r\n"),
        ] {
            assert_eq!(output::json_line(&run(&shown).unwrap()), line);
        }
        for shown in [
            "".into(),
            format!("{line}\n{line}"),
            line.replace("Reader", "READER"),
            line.replace("Study", "Work"),
            line.replace(&"a".repeat(64), &"b".repeat(64)),
            line.replace("\"error\":null,", ""),
            format!(" {line}"),
        ] {
            assert_eq!(run(&shown).unwrap_err(), Error::Conflict);
        }
        assert!(
            Cli::try_parse_from([
                "patina",
                "classify",
                "apply",
                "--reviewed",
                "shown.json",
                "--preview",
                "abc"
            ])
            .is_err()
        );
    }

    #[test]
    fn accepts_single_existing_and_shared_new_targets_and_preserves_literal_dates() {
        let (mut plan, mut reply) = batch();
        plan["changes"][1] =
            json!({"id":"website:docs.example","from":"other","revision":"2","create":"研读"});
        reply.data["items"][1]["to"] = json!("reader");
        reply.data["items"][1]["target_name"] = json!("研读");
        verify(output::json_line(&reply).as_bytes(), &plan, reply).unwrap();

        let (mut plan, mut reply) = batch();
        plan["changes"].as_array_mut().unwrap().remove(0);
        reply.data["items"].as_array_mut().unwrap().remove(0);
        reply.data["new_categories"] = json!({});
        reply.data["items"][0]["target_name"] = json!("2026-12-16T00:00:00Z");
        verify(output::json_line(&reply).as_bytes(), &plan, reply).unwrap();
    }

    #[test]
    fn drift_in_any_resolved_field_requires_review_even_with_the_same_digest() {
        let (plan, original) = batch();
        let shown = output::json_line(&original);
        for (path, value) in [
            ("/items/0/name", "READER"),
            ("/items/1/target_name", "study"),
            ("/items/0/from", "work"),
            ("/items/1/id", "website:other"),
            ("/new_categories/reader", "Study"),
        ] {
            let mut fresh = batch().1;
            *fresh.data.pointer_mut(path).unwrap() = json!(value);
            assert_eq!(
                verify(shown.as_bytes(), &plan, fresh).unwrap_err(),
                Error::Conflict
            );
        }
        let mut fresh = batch().1;
        fresh.data["extra"] = json!(true);
        assert_eq!(
            verify(shown.as_bytes(), &plan, fresh).unwrap_err(),
            Error::Conflict
        );
    }

    #[test]
    fn matching_replies_must_still_be_successful_complete_pending_batches() {
        let (plan, _) = batch();
        let reject = |reply: Reply| {
            assert!(verify(output::json_line(&reply).as_bytes(), &plan, reply).is_err());
        };
        let mut incompatible = batch().1;
        incompatible.protocol += 1;
        reject(incompatible);
        let mut failed = batch().1;
        failed.error = Some(Error::Conflict);
        reject(failed);
        for (path, value) in [
            ("/preview", json!("invalid")),
            ("/preview", json!("F".repeat(64))),
            ("/conflicts", json!(1)),
            ("/changes_history", json!(false)),
            ("/items", json!([])),
            ("/items/0/status", json!("missing")),
            ("/items/0/status", json!("already")),
            ("/items/0/status", json!("applied")),
            ("/items/1/id", json!("app:reader.exe")),
            ("/items/0/from", json!("work")),
            ("/items/0/name", Value::Null),
            ("/items/0/target_name", Value::Null),
            ("/items/0/to", json!("")),
            ("/items/1/to", json!("reader")),
            ("/new_categories", json!({"reader":"wrong"})),
            ("/new_categories", json!({"extra":"unknown"})),
        ] {
            let mut bad = batch().1;
            *bad.data.pointer_mut(path).unwrap() = value;
            reject(bad);
        }
        let mut missing = batch().1;
        missing.data.as_object_mut().unwrap().remove("conflicts");
        reject(missing);
        reject(Reply::ok(Value::Null));
    }
}
