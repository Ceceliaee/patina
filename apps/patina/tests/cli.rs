//! Paired Windows processes, isolated profile, no foreground window.
#[path = "cli/resources.rs"]
mod resources;
use chrono::{Local, TimeZone};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

struct Host(Child);
impl Drop for Host {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                assert!(status.success());
                return;
            }
            if Instant::now() > deadline {
                let _ = self.0.kill();
                let _ = self.0.wait();
                panic!("host did not drain")
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}
fn cli_output(root: &Path, args: &[&str], plan: Option<&Value>) -> std::process::Output {
    let exe = Path::new(env!("CARGO_BIN_EXE_patina")).with_file_name("patina-cli.exe");
    let mut child = Command::new(&exe)
        .arg("--json")
        .arg("--profile-parent")
        .arg(root)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Some(plan) = plan {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(plan.to_string().as_bytes())
            .unwrap()
    }
    child.wait_with_output().unwrap()
}

fn cli(root: &Path, args: &[&str], plan: Option<&Value>) -> (i32, Value) {
    let out = cli_output(root, args, plan);
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["protocol"], 1);
    (out.status.code().unwrap(), value)
}

fn reject_invalid_requests(root: &Path) {
    use patina_cli_protocol::{self as wire, Error, Reply, pipe::Endpoint};
    use tokio::{io::AsyncWriteExt, net::windows::named_pipe::ClientOptions};
    let dir = Path::new(env!("CARGO_BIN_EXE_patina")).parent().unwrap();
    let endpoint = Endpoint::new(dir, &root.join("Patina")).unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        for (raw, expected) in [
            (
                r#"{"protocol":7,"request":{"op":"resume"}}"#,
                Error::Incompatible,
            ),
            (
                r#"{"protocol":1,"request":{"op":"install_update"}}"#,
                Error::InvalidInput,
            ),
            ("{", Error::InvalidInput),
            ("", Error::InvalidInput),
        ] {
            let mut pipe = ClientOptions::new().open(&endpoint.name).unwrap();
            if raw.is_empty() {
                pipe.write_u32_le(wire::MAX_REQUEST as u32 + 1)
                    .await
                    .unwrap();
            } else {
                wire::write(&mut pipe, raw.as_bytes()).await.unwrap();
            }
            let reply: Reply = tokio::time::timeout(
                Duration::from_secs(3),
                wire::read(&mut pipe, wire::MAX_RESPONSE),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(reply.error, Some(expected));
            assert!(reply.data.is_null());
        }
        // Keep 16 partial frames plus the listening instance occupied. The
        // following client must get a retryable error, never a partial write.
        let mut held = Vec::new();
        for _ in 0..17 {
            let mut input =
                patina_test_support::polling::wait_observed("partial CLI frame", || {
                    ClientOptions::new()
                        .open(&endpoint.name)
                        .map_err(|e| e.to_string())
                })
                .unwrap();
            input.write_u32_le(256).await.unwrap();
            held.push(input);
        }
        let (code, refused) = cli(root, &["tracking", "resume"], None);
        assert_eq!((code, refused["error"].as_str()), (7, Some("busy")));
        drop(held);
    });
    patina_test_support::polling::wait_observed("CLI recovers from interrupted inputs", || {
        let (code, reply) = cli(root, &["tracking", "status"], None);
        if code == 0 && reply["data"]["paused"] == true {
            Ok(())
        } else {
            Err(reply.to_string())
        }
    })
    .unwrap();
}

fn drop_apply_response(root: &Path, plan: Value, digest: &str) {
    use patina_cli_protocol::{self as wire, Message, Request, pipe::Endpoint};
    use tokio::{io::AsyncReadExt, net::windows::named_pipe::ClientOptions};
    let dir = Path::new(env!("CARGO_BIN_EXE_patina")).parent().unwrap();
    let endpoint = Endpoint::new(dir, &root.join("Patina")).unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let mut pipe = ClientOptions::new().open(&endpoint.name).unwrap();
        let bytes = serde_json::to_vec(&Message {
            protocol: wire::VERSION,
            request: Request::Apply {
                plan,
                preview: digest.to_owned(),
            },
        })
        .unwrap();
        wire::write(&mut pipe, &bytes).await.unwrap();
        // Lose the body after the server has finished processing this request.
        assert!(
            tokio::time::timeout(Duration::from_secs(10), pipe.read_u32_le())
                .await
                .unwrap()
                .unwrap()
                > 0
        );
    });
}

fn seed(dir: &Path) {
    fs::create_dir(dir).unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let db=patina_activity::open_database(&dir.join("patina.db")).await.unwrap();
        patina_activity::Preferences::new(db.clone(),patina_activity::Locale::EnUs).set_automatic_updates(false).await.unwrap();
        for (k,v) in [("tracking_paused","1"),("__app_override::chrome.exe",r#"{"category":"office"}"#),("web_activity_enabled","0")]{
            sqlx::query("INSERT OR REPLACE INTO settings(key,value) VALUES(?,?)").bind(k).bind(v).execute(&db).await.unwrap();
        }
        let start=Local.with_ymd_and_hms(2025,3,4,11,50,0).single().unwrap().timestamp_millis();
        let id=sqlx::query("INSERT INTO sessions(exe_name,app_name,start_time,end_time,duration,window_title) VALUES('chrome.exe','Chrome',?1,?1+1800000,1800000,'Secret')")
            .bind(start).execute(&db).await.unwrap().last_insert_rowid();
        for (i,title) in ["Secret","工程进度"].into_iter().enumerate(){
            sqlx::query("INSERT INTO session_title_samples(session_id,start_time,end_time,title) VALUES(?1,?2,?2+900000,?3)")
                .bind(id).bind(start+i as i64*900000).bind(title).execute(&db).await.unwrap();
        }
        sqlx::query("INSERT INTO blocked_window_titles(app,title) VALUES('chrome.exe','Secret')").execute(&db).await.unwrap();
        sqlx::query("INSERT INTO web_activity_segments(browser_client_id,browser_kind,browser_exe_name,domain,normalized_domain,start_time,end_time,duration,created_at,updated_at,url) VALUES('test','chrome','chrome.exe','docs.example.com','docs.example.com',?1,?1+1200000,1200000,?1,?1+1200000,'https://docs.example.com/private')")
            .bind(start).execute(&db).await.unwrap();
        sqlx::query("INSERT INTO web_activity_native_sessions(segment_id,session_id) SELECT id,? FROM web_activity_segments").bind(id).execute(&db).await.unwrap();
        db.close().await;
    });
}
fn launch(root: &Path) -> Host {
    let path = r"C:\fixture\editor.exe";
    fs::write(root.join("native-probe-fixture.json"),serde_json::to_vec(&json!({
        "foreground":{"hwnd":"0x42","root_owner_hwnd":"0x42","process_id":42,"window_class":"Fixture","title":"Example","exe_name":"editor.exe","process_path":path,"is_afk":false,"idle_time_ms":0},
        "names":{(path):"Editor"}
    })).unwrap()).unwrap();
    Host(
        Command::new(env!("CARGO_BIN_EXE_patina"))
            .arg("--resume-tray")
            .env("PATINA_PROFILE_PARENT", root)
            .env("PATINA_DEV_SESSION", root)
            .env("PATINA_E2E", "1")
            .env("PATINA_E2E_NATIVE_FIXTURE", "1")
            .env("PATINA_E2E_DATA_ROOT", root)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap(),
    )
}

#[test]
#[ignore = "requires a Windows desktop and paired patina-cli test executable"]
fn paired_cli_lifecycle() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    let dir = root.join("Patina");
    seed(&dir);
    let marker = dir.join("cli.enabled");
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let pool=patina_activity::open_database(&dir.join("patina.db")).await.unwrap();
        sqlx::query("WITH RECURSIVE ids(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM ids WHERE i<1025) INSERT INTO settings(key,value) SELECT printf('__app_override::test%04d.exe',i),'{}' FROM ids").execute(&pool).await.unwrap();
        let time=Local.with_ymd_and_hms(2025,3,5,11,50,0).single().unwrap().timestamp_millis();
        sqlx::query("INSERT INTO anonymous_activity(id,start_time,end_time,observed_until,is_web) VALUES('anonymous-fixture',?1,?1+1200000,?1+1200000,0)").bind(time).execute(&pool).await.unwrap();
        pool.close().await;
    });
    fs::write(&marker, "1").unwrap();
    let status = ["tracking", "status"];
    let host = launch(root);
    let deadline = Instant::now() + Duration::from_secs(20);
    while cli(root, &status, None).0 != 0 {
        assert!(Instant::now() < deadline, "listener did not start");
        std::thread::sleep(Duration::from_millis(100));
    }
    let other = tempfile::tempdir().unwrap();
    reject_invalid_requests(root);
    assert_eq!(cli(other.path(), &status, None).0, 3);
    let invoke = |args: &[&str], plan: Option<&Value>| {
        let (code, reply) = cli(root, args, plan);
        assert_eq!(code, 0, "{args:?} {reply}");
        reply["data"].clone()
    };
    let run = |args: &[&str]| invoke(args, None);
    assert_eq!(run(&status)["paused"], true);
    let dates = "2025-03-04";
    for period in ["morning", "afternoon"] {
        let anon = run(&[
            "activity",
            "summary",
            "--range",
            "2025-03-05",
            "--period",
            period,
        ]);
        assert_eq!(anon["total_ms"], 600000, "{anon}");
        assert!(!anon.to_string().contains("anonymous-fixture"));
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut offset = 0;
    loop {
        let p = run(&[
            "classify",
            "list",
            "--kind",
            "app",
            "--limit",
            "271",
            "--offset",
            &offset.to_string(),
        ]);
        for item in p["items"].as_array().unwrap() {
            assert!(ids.insert(item["id"].as_str().unwrap().to_owned()));
        }
        match p["next_offset"].as_u64() {
            Some(n) => {
                assert!(n > offset);
                offset = n;
            }
            None => break,
        }
    }
    assert_eq!(ids.len(), 1025);
    let first = run(&["classify", "list", "--kind", "app", "--limit", "1"]);
    let app = &first["items"][0];
    let retry = json!({"profile":first["profile"],"changes":[{"id":app["id"],"from":app["from"],"revision":app["revision"],"create":"新分类"}]});
    let approved = invoke(&["classify", "preview"], Some(&retry));
    let digest = approved["preview"].as_str().unwrap();
    drop_apply_response(root, retry.clone(), digest);
    let again = invoke(&["classify", "apply", "--preview", digest], Some(&retry));
    assert_eq!(again["items"][0]["status"], "already");
    assert_eq!(
        run(&["classify", "categories"])["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["name"] == "新分类")
            .count(),
        1
    );
    assert_eq!(run(&["activity", "current"])["state"], "paused");
    let empty = run(&["activity", "summary", "--range", "2025-03-01"]);
    assert_eq!(empty["count"], 0);
    assert_eq!(empty["total_ms"], 0);
    assert_eq!(
        run(&[
            "activity",
            "summary",
            "--by",
            "website",
            "--interval",
            "day",
            "--range",
            dates
        ])["items"][0]["daily_ms"],
        json!([1200000])
    );
    let catalog = run(&["classify", "categories"]);
    assert!(
        catalog["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["id"] == "development")
    );
    let page1 = run(&["classify", "list", "--scope", "all", "--limit", "1"]);
    let page2 = run(&[
        "classify", "list", "--scope", "all", "--limit", "1", "--offset", "1",
    ]);
    assert_eq!(page1["next_offset"], 1);
    assert_ne!(page1["items"][0]["id"], page2["items"][0]["id"]);
    let summary = ["activity", "summary", "--by", "category", "--range", dates];
    let before = run(&summary);
    assert_eq!(before["total_ms"], 1800000, "{before}");
    assert_eq!(before["items"][0]["id"], "office", "{before}");
    assert_eq!(
        run(&[
            "activity", "summary", "--period", "morning", "--range", dates
        ])["total_ms"],
        600000
    );
    let timeline = run(&[
        "activity", "timeline", "--range", dates, "--from", "11:50", "--to", "12:10",
    ]);
    assert!(!timeline.to_string().contains("Secret") && !timeline.to_string().contains("private"));
    assert_eq!(timeline["items"][0]["duration_ms"], 1200000, "{timeline}");
    let titles = run(&["activity", "titles", "--range", dates]);
    assert!(!titles.to_string().contains("Secret"));
    assert_eq!(titles["items"][0]["title"], "工程进度", "{titles}");
    assert_eq!(
        run(&[
            "activity",
            "titles",
            "--app",
            "chrome.exe",
            "--title",
            "工程进度",
            "--range",
            dates
        ])["items"][0]["duration_ms"],
        900000
    );
    assert_eq!(
        run(&["activity", "search", "--query", "Secret", "--range", dates])["count"],
        0
    );
    let list = run(&["classify", "list", "--kind", "website"]);
    let item = &list["items"][0];
    let plan = json!({"profile":list["profile"],"changes":[{"id":item["id"],"from":item["from"],"revision":item["revision"],"to":"development"}]});
    let shown = cli_output(root, &["classify", "preview"], Some(&plan));
    assert!(shown.status.success());
    let reviewed = root.join("shown.json");
    fs::write(&reviewed, shown.stdout).unwrap();
    let verify = [
        "classify",
        "preview",
        "--reviewed",
        reviewed.to_str().unwrap(),
    ];
    let preview = invoke(&verify, Some(&plan));
    assert_eq!(run(&summary)["items"], before["items"]);
    let apply = [
        "classify",
        "apply",
        "--preview",
        preview["preview"].as_str().unwrap(),
    ];
    assert_eq!(invoke(&apply, Some(&plan))["items"][0]["status"], "applied");
    let (code, stale) = cli(root, &verify, Some(&plan));
    assert_eq!(code, 5);
    assert_eq!(stale["error"], "conflict");
    assert!(stale["data"].is_null());
    assert_eq!(invoke(&apply, Some(&plan))["items"][0]["status"], "already");
    let after = run(&summary);
    assert_eq!(after["total_ms"], 1800000);
    assert_eq!(after["items"][0]["id"], "development", "{after}");
    assert_eq!(after["items"][0]["duration_ms"], 1200000);
    assert_eq!(after["items"][1]["duration_ms"], 600000);
    let one = run(&[
        "activity", "summary", "--by", "category", "--range", dates, "--limit", "1",
    ]);
    assert_eq!(one["total_ms"], 1800000);
    assert_eq!(one["count"], 2);
    assert_eq!(one["items"].as_array().unwrap().len(), 1);
    for path in [
        dir.join("patina.db"),
        dir.join("private.json"),
        root.join("missing").join("test.csv"),
    ] {
        let (code, _) = cli(
            root,
            &[
                "export",
                "--format",
                "csv",
                "--range",
                dates,
                "--output",
                path.to_str().unwrap(),
            ],
            None,
        );
        assert!(matches!(code, 5 | 8));
    }
    assert_eq!(
        run(&["activity", "summary", "--range", dates])["total_ms"],
        1800000
    );
    for format in ["csv", "markdown", "parquet", "sqlite"] {
        let file = root.join(format!("中文 报告.{format}"));
        let export = [
            "export",
            "--range",
            dates,
            "--format",
            format,
            "--output",
            file.to_str().unwrap(),
        ];
        assert_eq!(run(&export)["rows"], 2);
        let bytes = fs::read(&file).unwrap();
        assert!(!bytes.is_empty());
        assert!(!String::from_utf8_lossy(&bytes).contains("private"));
        assert_eq!(cli(root, &export, None).0, 5);
        assert_eq!(fs::read(&file).unwrap(), bytes);
    }
    for (action, expected) in [
        ("pause", true),
        ("resume", false),
        ("resume", false),
        ("pause", true),
    ] {
        assert_eq!(run(&["tracking", action])["paused"], expected);
        assert_eq!(run(&status)["paused"], expected);
    }
    drop(host);
    assert_eq!(cli(root, &status, None).0, 3);
    fs::remove_file(marker).unwrap();
    let _disabled = launch(root);
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!(cli(root, &status, None).0, 3);
}
