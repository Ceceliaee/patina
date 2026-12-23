use super::*;
use patina_activity::{ExportDataRequest, StorageRequest as R};
use patina_activity_model::views::storage::StorageReply;
use serde_json::json;

#[path = "storage/migration.rs"]
mod migration;
#[path = "storage/title_evidence.rs"]
mod title_evidence;
#[path = "storage/title_property.rs"]
mod title_property;

macro_rules! response {
    ($value:expr, $kind:ident) => {
        match $value {
            StorageReply::$kind(value) => value,
            _ => panic!("Expected {}", stringify!($kind)),
        }
    };
}

#[path = "storage/csv_migration.rs"]
mod csv_migration;

#[test]
fn restore_tauri_1_10_snapshot_to_a_fresh_profile() -> Result<(), Error> {
    let root = tempfile::tempdir()?;
    let archive = root.path().join("backup.zip");
    let snapshot = include_bytes!("../../../test-support/fixtures/patina-1.10.0.zip");
    fs::write(&archive, snapshot)?;
    let profile = root.path().join("Patina");
    fs::create_dir(&profile)?;
    let db = profile.join("patina.db");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(async {
        let pool = patina_activity::open_database(&db).await?;
        let storage = patina_activity::StorageOperations::new(
            &profile,
            &db,
            pool.clone(),
            patina_activity::RecordingSignals::new(|| {}),
            rt.handle().clone(),
        );
        let preview = response!(
            storage
                .request(R::PreviewRestore(archive.to_string_lossy().into()))
                .await?,
            Restore
        )
        .preview;
        assert_eq!(preview.app_version, "1.10.0");
        assert!(preview.restore_supported);
        assert_eq!(preview.session_count, 1);
        storage
            .request(R::Restore {
                hash: preview.hash,
                replace: true,
            })
            .await?;
        let duration: i64 = sqlx::query_scalar(
            "SELECT duration FROM sessions WHERE exe_name='fixture-released.exe'",
        )
        .fetch_one(&pool)
        .await?;
        let setting: String =
            sqlx::query_scalar("SELECT value FROM settings WHERE key='test_published_handoff'")
                .fetch_one(&pool)
                .await?;
        assert_eq!(duration, 60_000);
        assert_eq!(setting, "v1.10.0");
        assert_eq!(fs::read(archive)?, snapshot.as_slice());
        pool.close().await;
        Ok(())
    })
}

#[test]
fn storage_round_trip_and_migration() -> Result<(), Error> {
    let root = tempfile::tempdir()?;
    let profile = root.path().join("profile");
    fs::create_dir(&profile)?;
    let profile = profile.canonicalize()?;
    let db = profile.join("patina.db");
    // The seed includes activity until 01:10. Export only a completed day, even at midnight.
    let yesterday = Local::now().date_naive().pred_opt().unwrap();
    fixture::seed_profile_on(&db, false, yesterday)?;
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let pool = rt.block_on(patina_activity::open_database(&db))?;
    let storage = patina_activity::StorageOperations::new(
        &profile,
        &db,
        pool.clone(),
        patina_activity::RecordingSignals::new(|| {}),
        rt.handle().clone(),
    );
    let request = |r| rt.block_on(storage.request(r));
    let preferences = json!({"format":"parquet","mode":"week","fields":{"csv":["app_name"],"parquet":["start_time","end_time"]}});
    request(R::ExportPreferences(Some(serde_json::from_value(
        preferences.clone(),
    )?)))?;
    assert_eq!(
        serde_json::to_value(response!(
            request(R::ExportPreferences(None))?,
            ExportPreferences
        ))?,
        preferences
    );
    request(R::ResumeAfterUpdate(Some("About".into())))?;
    assert_eq!(
        response!(request(R::ResumeAfterUpdate(None))?, Text).as_deref(),
        Some("About")
    );
    assert!(response!(request(R::ResumeAfterUpdate(None))?, Text).is_none());
    assert!(request(R::ResumeAfterUpdate(Some("unexpected".into()))).is_err());
    use patina_activity_model::views::preferences::{
        ClassificationSort, MainNavigation, MainSection,
    };
    let navigation = patina_activity::Preferences::new(pool.clone(), patina_activity::Locale::EnUs);
    assert!(!rt.block_on(navigation.automatic_updates())?);
    rt.block_on(navigation.set_automatic_updates(true))?;
    let reopened = patina_activity::Preferences::new(pool.clone(), patina_activity::Locale::EnUs);
    assert!(rt.block_on(reopened.automatic_updates())?);
    rt.block_on(reopened.set_automatic_updates(false))?;
    assert!(!rt.block_on(navigation.automatic_updates())?);
    rt.block_on(
        sqlx::query("INSERT INTO settings(key,value) VALUES('__ui_history_modes','[2,1,1]')")
            .execute(&pool),
    )?;
    assert_eq!(
        rt.block_on(navigation.main_navigation())?,
        MainNavigation::default()
    );
    assert_eq!(rt.block_on(navigation.history_modes(None))?.0, [2, 1]);
    rt.block_on(
        sqlx::raw_sql(
            "DELETE FROM settings WHERE key='hourly_activity_chart_mode';
         UPDATE settings SET value='[1,2,1]' WHERE key='__ui_history_modes';",
        )
        .execute(&pool),
    )?;
    assert!(
        rt.block_on(navigation.main_navigation())?
            .hourly_by_category
    );
    assert_eq!(rt.block_on(navigation.history_modes(None))?.0, [1, 2]);
    rt.block_on(sqlx::query("INSERT OR REPLACE INTO settings(key,value) VALUES('__ui_classification_app_sort','\"ProgramName\"')").execute(&pool))?;
    let legacy = rt.block_on(navigation.main_navigation())?;
    assert_eq!(
        legacy.classification_app_sort,
        ClassificationSort::Identifier
    );
    assert_eq!(
        legacy.classification_web_sort,
        ClassificationSort::DisplayName
    );
    assert_eq!(legacy.data_period, patina_activity_model::DayPeriod::All);
    let history = MainNavigation {
        section: MainSection::History,
        data_view: patina_activity_model::views::preferences::DataView::Detail,
        data_kind: patina_activity_model::SeriesKind::Web,
        data_period: patina_activity_model::DayPeriod::Evening,
        sidebar_labels: true,
        hourly_by_category: true,
        classification_app_sort: ClassificationSort::TotalUsage,
        classification_web_sort: ClassificationSort::Identifier,
    };
    let titles = MainNavigation {
        data_view: patina_activity_model::views::preferences::DataView::Titles,
        classification_app_sort: ClassificationSort::RecentlyUsed,
        classification_web_sort: ClassificationSort::ActiveDays,
        ..history
    };
    rt.block_on(navigation.save_main_navigation(titles))?;
    assert_eq!(rt.block_on(navigation.main_navigation())?, titles);
    rt.block_on(navigation.save_main_navigation(history))?;
    assert_eq!(rt.block_on(navigation.main_navigation())?, history);
    request(R::ResumeAfterUpdate(Some("About".into())))?;
    assert_eq!(
        rt.block_on(navigation.main_navigation())?,
        MainNavigation {
            section: MainSection::About,
            ..history
        }
    );
    assert_eq!(
        rt.block_on(navigation.main_navigation())?.section,
        MainSection::About
    );
    assert!(response!(request(R::ResumeAfterUpdate(None))?, Text).is_none());
    rt.block_on(
        sqlx::query("UPDATE settings SET value='obsolete' WHERE key IN ('__ui_main_section','__ui_data_kind','__ui_data_period','__ui_sidebar_labels','__ui_classification_app_sort','__ui_classification_web_sort')")
            .execute(&pool),
    )?;
    assert_eq!(
        rt.block_on(navigation.main_navigation())?,
        MainNavigation {
            section: MainSection::Today,
            data_view: patina_activity_model::views::preferences::DataView::Detail,
            hourly_by_category: true,
            ..Default::default()
        }
    );
    assert!(response!(request(R::Info)?, Info).install.is_absolute());
    let csv = root.path().join("input.csv");
    fs::write(
        &csv,
        "record_type,start_time,end_time,duration_ms,exe_name,app_name,title,category\nexact_session,2024-01-01T05:00:00Z,2024-01-01T05:01:00Z,60000,fixture.exe,Fixture,Sample,\n",
    )?;
    let file = csv.to_str().unwrap().to_owned();
    let preview = response!(request(R::PreviewCsv(file.clone()))?, Csv);
    assert_eq!(preview.valid_records, 1);
    let import = || R::Import {
        path: file.clone(),
        fingerprint: preview.file_fingerprint.clone(),
    };
    let imported = response!(request(import())?, Imported);
    assert_eq!(imported.imported_records, 1);
    assert_eq!(response!(request(import())?, Imported).duplicate_records, 1);
    let id = imported.batch_id.unwrap();
    let title_duration = || -> Result<Option<i64>, Error> {
        let q = patina_activity::ActivityQueries::new(pool.clone());
        let day = 1_704_085_200_000;
        Ok(rt
            .block_on(q.title_usage(Some((day, day)), patina_activity::Locale::EnUs, None))?
            .rows
            .into_iter()
            .find(|r| r.title == "Sample" && r.app == "fixture.exe")
            .map(|r| r.duration))
    };
    assert_eq!(title_duration()?, Some(60_000));
    for format in ["csv", "markdown", "parquet", "sqlite"] {
        let path = root.path().join(format!("history.{format}"));
        assert!(
            response!(
                request(R::Export(ExportDataRequest {
                    format: format.into(),
                    output_path: path.to_string_lossy().into(),
                    start_time: None,
                    end_time: None,
                    selected_fields: None
                }))?,
                ExportCount
            ) > 0
        );
        assert!(path.metadata()?.len() > 0);
    }
    assert!(request(R::Backup(db.clone())).is_err());
    assert!(request(R::Backup(".".into()))
        .err()
        .expect("the current working directory is not a file-picker destination")
        .to_string()
        .contains("absolute"));
    assert_eq!(
        request(R::Backup(root.path().to_owned()))
            .err()
            .expect("directory cannot receive a snapshot")
            .to_string(),
        "backup target must name a file"
    );
    let archive = root.path().join("snapshot.zip");
    request(R::Backup(archive.clone()))?;
    request(R::DeleteBatch(id.clone()))?;
    assert_eq!(title_duration()?, None);
    let preview = response!(
        request(R::PreviewRestore(archive.to_string_lossy().into()))?,
        Restore
    );
    assert!(matches!(
        request(R::Restore {
            hash: "bad".into(),
            replace: false
        }),
        Err(patina_activity::ActivityError::Conflict(_))
    ));
    request(R::Restore {
        hash: preview.preview.hash,
        replace: false,
    })?;
    assert!(response!(request(R::Batches)?, Batches)
        .iter()
        .any(|b| b.source_name == "input.csv"));
    let preview = response!(
        request(R::PreviewRestore(archive.to_string_lossy().into()))?,
        Restore
    );
    request(R::Restore {
        hash: preview.preview.hash,
        replace: true,
    })?;
    assert_eq!(title_duration()?, Some(60_000));
    assert!(response!(request(R::Batches)?, Batches)
        .iter()
        .any(|b| b.id == id));
    request(R::Cleanup(180))?;
    assert!(!response!(request(R::Batches)?, Batches)
        .iter()
        .any(|b| b.id == id));
    let out = root.path().join("automatic");
    fs::create_dir(&out)?;
    for backup in [false, true] {
        let mut input =
            json!({"enabled":true,"cadence":"weekly","weekday":2,"localTimeMinutes":1260});
        if backup {
            input["target"] = json!({"kind":"local","targetDir":out});
        } else {
            input["format"] = json!("csv");
            input["targetDir"] = json!(out);
            input["selectedFields"] = json!(["app_name", "start_time"]);
        }
        if backup {
            let saved = response!(
                request(R::SaveBackupSchedule(serde_json::from_value(input)?))?,
                BackupSchedule
            );
            assert!(saved.config.enabled);
            assert_eq!(
                response!(request(R::Schedule { backup })?, BackupSchedule)
                    .config
                    .weekday,
                Some(2)
            );
        } else {
            let saved = response!(
                request(R::SaveExportSchedule(serde_json::from_value(input)?))?,
                ExportSchedule
            );
            assert!(saved.config.enabled);
            assert_eq!(
                response!(request(R::Schedule { backup })?, ExportSchedule)
                    .config
                    .weekday,
                Some(2)
            );
        }
    }
    let next = root.path().join("moved");
    fs::create_dir(&next)?;
    let target = next.join("Patina");
    fs::create_dir(&target)?;
    fs::create_dir_all(profile.join("backups"))?;
    fs::write(profile.join("backups/sample.zip"), b"saved-backup")?;
    let preview_move = response!(request(R::PreviewMove(Some(next.clone())))?, Move);
    assert_eq!(preview_move.to, target.canonicalize()?);
    let next = target;
    let occupied = next.join("patina.db");
    fs::write(&occupied, b"keep")?;
    assert!(request(R::Move(Some(next.clone()))).is_err());
    assert_eq!(fs::read(&occupied)?, b"keep");
    fs::remove_file(&occupied)?;
    request(R::Move(Some(next.clone())))?;
    rt.block_on(pool.close());
    drop(storage);
    // A file created by another process after confirmation must survive restart.
    fs::write(&occupied, b"keep")?;
    assert_eq!(patina_activity::prepare_database_for_startup(&profile)?, db);
    assert_eq!(fs::read(&occupied)?, b"keep");
    let state: serde_json::Value =
        serde_json::from_slice(&fs::read(profile.join("database-location.json"))?)?;
    assert!(state["pending"].is_null());
    assert!(state["move_error"].is_string());
    fs::remove_file(&occupied)?;
    // Resume after the new DB has been published but the active pointer still names the source.
    let stage = next.join(".patina-move-fixture");
    fs::copy(&db, &stage)?;
    fs::hard_link(&stage, &occupied)?;
    fs::write(
        profile.join("database-location.json"),
        serde_json::to_vec(&json!({"active":profile,"pending":next,"staged":stage}))?,
    )?;
    let moved = patina_activity::prepare_database_for_startup(&profile)
        .map_err(|e| format!("apply directory move: {e}"))?;
    assert_eq!(moved.canonicalize()?, occupied.canonicalize()?);
    assert_eq!(fs::read(next.join("backups/sample.zip"))?, b"saved-backup");
    assert!(!profile.join("backups/sample.zip").exists());
    let moved_pool = rt.block_on(patina_activity::open_database(&moved))?;
    let moved_storage = patina_activity::StorageOperations::new(
        &profile,
        &moved,
        moved_pool.clone(),
        patina_activity::RecordingSignals::new(|| {}),
        rt.handle().clone(),
    );
    let settings = rt.block_on(moved_storage.request(R::Schedule { backup: true }))?;
    assert_eq!(response!(settings, BackupSchedule).config.weekday, Some(2));
    rt.block_on(moved_storage.request(R::Move(None)))?;
    rt.block_on(moved_pool.close());
    drop(moved_storage);
    assert_eq!(
        patina_activity::prepare_database_for_startup(&profile)?.canonicalize()?,
        db.canonicalize()?
    );
    assert_eq!(
        fs::read(profile.join("backups/sample.zip"))?,
        b"saved-backup"
    );
    let roaming = root.path().join("another-user-path");
    fs::rename(&profile, &roaming)?;
    let roaming = roaming.canonicalize()?;
    assert_eq!(
        patina_activity::prepare_database_for_startup(&roaming)?,
        roaming.join("patina.db")
    );
    patina_storage::location::schedule_storage_move(&roaming, Some(&next))?;
    assert_eq!(
        patina_activity::prepare_database_for_startup(&roaming)?,
        occupied.canonicalize()?
    );
    assert_eq!(fs::read(next.join("backups/sample.zip"))?, b"saved-backup");
    Ok(())
}

#[test]
#[ignore = "Windows Credential Manager and loopback WebDAV fixture"]
fn storage_webdav_round_trip() -> Result<(), Error> {
    storage_webdav_fixture(false)
}

#[test]
#[ignore = "Windows Credential Manager and a full-size SQLite backup over loopback"]
fn large_snapshot_webdav_upload_and_preview() -> Result<(), Error> {
    storage_webdav_fixture(true)
}

fn storage_webdav_fixture(large: bool) -> Result<(), Error> {
    use std::{
        collections::HashMap,
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc, Mutex,
        },
        time::Duration,
    };
    let root = tempfile::tempdir()?;
    let profile = root.path().join("profile");
    fs::create_dir(&profile)?;
    let db = profile.join("patina.db");
    seed(&db)?;
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let address = listener.local_addr()?;
    listener.set_nonblocking(true)?;
    let done = Arc::new(AtomicBool::new(false));
    let stop = done.clone();
    let scheduled_digest = Arc::new(Mutex::new(None::<String>));
    let served_digest = scheduled_digest.clone();
    let server = std::thread::spawn(move || -> std::io::Result<()> {
        let mut objects = HashMap::<String, Vec<u8>>::new();
        while !stop.load(Ordering::Acquire) {
            let (stream, _) = match listener.accept() {
                Ok(pair) => pair,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                }
                Err(e) => return Err(e),
            };
            stream.set_nonblocking(false)?;
            stream.set_read_timeout(Some(Duration::from_secs(5)))?;
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            reader.read_line(&mut line)?;
            let mut parts = line.split_whitespace();
            let method = parts.next().unwrap_or("").to_owned();
            let path = parts.next().unwrap_or("").to_owned();
            let mut length = 0;
            let mut credential = false;
            let mut create_only = false;
            loop {
                line.clear();
                if reader.read_line(&mut line)? == 0 || line == "\r\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':') {
                    if k.eq_ignore_ascii_case("content-length") {
                        length = v.trim().parse().unwrap();
                    }
                    if k.eq_ignore_ascii_case("authorization") {
                        credential = v.trim() == "Basic Zml4dHVyZTogIGZpeHR1cmUtc2VjcmV0ICA=";
                    }
                    if k.eq_ignore_ascii_case("if-none-match") {
                        create_only = v.trim() == "*";
                    }
                }
            }
            let mut data = vec![0; length];
            reader.read_exact(&mut data)?;
            let (code, response) = if !credential {
                ("401 Unauthorized", vec![])
            } else {
                match method.as_str() {
                    "PROPFIND" => {
                        let xml = format!(
                            r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>{path}</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#
                        );
                        ("207 Multi-Status", xml.into_bytes())
                    }
                    "PUT" if create_only && objects.contains_key(&path) => {
                        ("412 Precondition Failed", vec![])
                    }
                    "PUT" => {
                        objects.insert(path, data);
                        ("201 Created", vec![])
                    }
                    "GET" => match objects.get(&path) {
                        Some(value) if path.ends_with("/backup-index.json") => {
                            let mut index: serde_json::Value = serde_json::from_slice(value)?;
                            if let Some(hash) = served_digest.lock().unwrap().as_ref() {
                                index["backups"][0]["origin"] = "scheduled".into();
                                index["backups"][0]["archiveSha256"] = hash.clone().into();
                            }
                            ("200 OK", serde_json::to_vec(&index)?)
                        }
                        Some(value) => ("200 OK", value.clone()),
                        None => ("404 Not Found", vec![]),
                    },
                    _ => ("405 Method Not Allowed", vec![]),
                }
            };
            let mut stream = reader.into_inner();
            write!(
                stream,
                "HTTP/1.1 {code}\r\nContent-Length: {}\r\nETag: \"fixture\"\r\nConnection: close\r\n\r\n",
                response.len()
            )?;
            stream.write_all(&response)?;
        }
        Ok(())
    });
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let pool = rt.block_on(patina_activity::open_database(&db))?;
    let storage = patina_activity::StorageOperations::new(
        &profile,
        &db,
        pool.clone(),
        patina_activity::RecordingSignals::new(|| {}),
        rt.handle().clone(),
    );
    let request = |r| rt.block_on(storage.request(r));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<(), Error> {
        if large {
            rt.block_on(sqlx::query("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<512)
                INSERT INTO icon_cache(exe_name,icon_base64,last_updated) SELECT 'large-'||i||'.exe',hex(zeroblob(524288)),1 FROM n").execute(&pool))?;
        }
        request(R::DavSave {
            url: format!("http://{address}"),
            username: "fixture".into(),
            directory: "/backup".into(),
            password: Some("  fixture-secret  ".into()),
        })?;
        request(R::DavTest {
            url: format!("http://{address}"),
            username: "fixture".into(),
            directory: "/backup".into(),
            password: None,
        })?;
        let upload = |directory: &str| R::DavUpload {
            file: "Fixture snapshot.zip".into(),
            url: format!("http://{address}"),
            username: "fixture".into(),
            directory: directory.into(),
        };
        assert!(matches!(
            request(upload("/different")),
            Err(patina_activity::ActivityError::Conflict(_))
        ));
        let uploaded = response!(request(upload("/backup"))?, DavUpload);
        if !large {
            assert!(matches!(
                request(upload("/backup")),
                Err(patina_activity::ActivityError::Conflict(_))
            ));
        }
        assert!(uploaded.index_updated, "{:?}", uploaded.index_message);
        let list = response!(request(R::DavList)?, DavList);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].file_name, "Fixture snapshot.zip");
        let preview = response!(request(R::DavDownload(list[0].id.clone()))?, Restore);
        assert!(preview.preview.restore_supported);
        if !large {
            let hash = preview.preview.hash.to_ascii_uppercase();
            *scheduled_digest.lock().unwrap() = Some(hash.clone());
            let verified = response!(request(R::DavDownload(list[0].id.clone()))?, Restore);
            assert!(verified.preview.hash.eq_ignore_ascii_case(&hash));
            for index in [0, 31, 63] {
                let mut wrong = hash.clone();
                let replacement = if wrong.as_bytes()[index] == b'0' {
                    "1"
                } else {
                    "0"
                };
                wrong.replace_range(index..index + 1, replacement);
                *scheduled_digest.lock().unwrap() = Some(wrong);
                let rejected = request(R::DavDownload(list[0].id.clone()));
                assert!(
                    matches!(rejected, Err(error) if error.to_string().contains("remote backup checksum mismatch"))
                );
            }

            for order in [
                [0, 1, 2],
                [0, 2, 1],
                [1, 0, 2],
                [1, 2, 0],
                [2, 0, 1],
                [2, 1, 0],
            ] {
                let save = |user: &str| R::DavSave {
                    url: format!("http://{address}"),
                    username: user.into(),
                    directory: "/backup".into(),
                    password: Some(format!("  {user}-secret  ")),
                };
                request(save("previous"))?;
                let [first, second, third] = order.map(|action| match action {
                    0 => save("replacement"),
                    1 => R::DavClear,
                    _ => R::DavInfo,
                });
                let (a, b, c) = rt.block_on(async {
                    tokio::join!(biased; storage.request(first), storage.request(second), storage.request(third))
                });
                for reply in [a, b, c] {
                    let state = response!(reply?, DavConfig);
                    assert_eq!(state.has_secret, state.config.is_some());
                }
                let final_state = response!(request(R::DavInfo)?, DavConfig);
                let secret = response!(request(R::DavReveal(0))?, Text);
                let expected = final_state.config.map(|config| {
                    assert_eq!(config.username, "replacement");
                    "  replacement-secret  ".to_owned()
                });
                assert_eq!(secret, expected, "{order:?}");
            }
        }
        if large {
            let mut zip = zip::ZipArchive::new(fs::File::open(preview.file_path)?)?;
            let compact = zip.by_name("database/patina.db")?.size();
            assert!(compact > 512 * 1024 * 1024);
            assert_eq!(preview.preview.icon_cache_count, 512);
            eprintln!("WebDAV compact={compact} zip={}", list[0].size_bytes);
        }
        Ok(())
    }));
    let cleared = request(R::DavClear);
    done.store(true, Ordering::Release);
    server.join().unwrap()?;
    cleared?;
    match result {
        Ok(result) => result,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}
