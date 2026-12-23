use super::*;

#[tokio::test]
async fn desktop_export_preserves_the_picked_path_and_requires_explicit_replacement(
) -> Result<(), Error> {
    let dir = tempfile::tempdir()?;
    let path = |name: &str| dir.path().join(name);
    let pool = patina_activity::open_database(&path("patina.db")).await?;
    let storage = patina_activity::StorageOperations::new(
        dir.path(),
        &path("patina.db"),
        pool.clone(),
        patina_activity::RecordingSignals::new(|| {}),
        tokio::runtime::Handle::current(),
    );
    let request = |name: &str| ExportDataRequest {
        format: "csv".into(),
        output_path: path(name).to_string_lossy().into_owned(),
        start_time: None,
        end_time: None,
        selected_fields: None,
    };
    fs::write(path("report.csv"), "original")?;
    for name in ["report", "report.v2"] {
        storage.request(R::Export(request(name))).await?;
        assert!(path(name).is_file());
    }
    assert!(matches!(
        storage.request(R::Export(request("report.csv"))).await?,
        StorageReply::ExportExists
    ));
    assert_eq!(fs::read(path("report.csv"))?, b"original");
    storage
        .request(R::ReplaceExport(request("report.csv")))
        .await?;
    assert_ne!(fs::read(path("report.csv"))?, b"original");
    assert!(storage
        .request(R::ReplaceExport(request("patina.db")))
        .await
        .is_err());
    pool.close().await;
    Ok(())
}

#[tokio::test]
async fn desktop_export_round_trips_across_profiles_and_preserves_batch_ownership(
) -> Result<(), Error> {
    let root = tempfile::tempdir()?;
    let profile = |name: &str| root.path().join(name);
    let mut profiles = Vec::new();
    for name in ["source", "destination", "restored"] {
        let directory = profile(name);
        fs::create_dir(&directory)?;
        let file = directory.join("patina.db");
        let pool = patina_activity::open_database(&file).await?;
        let storage = patina_activity::StorageOperations::new(
            &directory,
            &file,
            pool.clone(),
            patina_activity::RecordingSignals::new(|| {}),
            tokio::runtime::Handle::current(),
        );
        profiles.push((pool, storage));
    }
    let [(source, from), (target, to), (restored, after_restore)] = profiles.as_slice() else {
        unreachable!()
    };
    sqlx::query(
        "INSERT INTO sessions(app_name,exe_name,window_title,start_time,end_time,duration)
        VALUES('Editor','editor.exe','Report',100123,100499,376)",
    )
    .execute(source)
    .await?;
    sqlx::query("INSERT INTO web_activity_segments(browser_client_id,browser_kind,browser_exe_name,domain,normalized_domain,url,title,start_time,end_time,duration,created_at,updated_at)
        VALUES('browser-1','edge','msedge.exe','docs.example.org','docs.example.org','https://docs.example.org/a','''=Title',102222,103551,1329,102222,103551)").execute(source).await?;
    sqlx::query("INSERT INTO settings(key,value) VALUES('__web_site::example.org','{\"version\":2,\"category\":\"development\"}')").execute(source).await?;
    sqlx::query("INSERT INTO anonymous_activity VALUES('app',104333,105222,105222,0),('web',106444,109777,109777,1)").execute(source).await?;
    for db in [source, target, restored] {
        sqlx::query("INSERT INTO anonymous_activity VALUES('local',201234,201999,201999,0)")
            .execute(db)
            .await?;
    }
    let csv = profile("default.csv").to_string_lossy().into_owned();
    let export = |path: &str| {
        R::Export(ExportDataRequest {
            format: "csv".into(),
            output_path: path.into(),
            start_time: None,
            end_time: None,
            selected_fields: None,
        })
    };
    assert_eq!(response!(from.request(export(&csv)).await?, ExportCount), 5);
    let preview = response!(to.request(R::PreviewCsv(csv.clone())).await?, Csv);
    assert_eq!(
        (
            preview.valid_records,
            preview.error_records,
            preview.duplicate_records
        ),
        (5, 0, 1)
    );
    let commit = R::Import {
        path: csv.clone(),
        fingerprint: preview.file_fingerprint,
    };
    sqlx::query("CREATE TRIGGER fail_csv BEFORE INSERT ON anonymous_activity BEGIN SELECT RAISE(ABORT,'late import failure'); END").execute(target).await?;
    assert!(to.request(commit.clone()).await.is_err());
    let rolled_back:(i64,i64,i64) = sqlx::query_as("SELECT (SELECT count(*) FROM import_batches),(SELECT count(*) FROM import_exact_sessions),(SELECT count(*) FROM web_activity_segments)").fetch_one(target).await?;
    assert_eq!(rolled_back, (0, 0, 0));
    sqlx::query("DROP TRIGGER fail_csv").execute(target).await?;
    let first = response!(to.request(commit.clone()).await?, Imported);
    assert_eq!(first.imported_records, 4);
    assert_eq!(
        response!(to.request(commit).await?, Imported).duplicate_records,
        5
    );
    let check = async |pool: &sqlx::SqlitePool| -> Result<(), Error> {
        let web:(String,String,i64,i64,String) = sqlx::query_as("SELECT normalized_domain,title,start_time,duration,browser_exe_name FROM web_activity_segments").fetch_one(pool).await?;
        assert_eq!(
            web,
            (
                "docs.example.org".into(),
                "'=Title".into(),
                102222,
                1329,
                String::new()
            )
        );
        let app: (String, i64, i64) =
            sqlx::query_as("SELECT window_title,start_time,duration FROM import_exact_sessions")
                .fetch_one(pool)
                .await?;
        assert_eq!(app, ("Report".into(), 100123, 376));
        let queries = patina_activity::ActivityQueries::new(pool.clone());
        let history = queries
            .history_source(
                100123,
                None,
                false,
                false,
                patina_activity::Locale::EnUs,
                None,
            )
            .await?;
        assert!(history
            .apps
            .iter()
            .any(|(key, _, ms)| key == "editor.exe" && *ms == 376));
        let websites = queries
            .history_source(
                100123,
                None,
                false,
                true,
                patina_activity::Locale::EnUs,
                None,
            )
            .await?;
        assert!(websites
            .apps
            .iter()
            .any(|(key, _, ms)| key.contains("example.org") && *ms == 1329));
        assert!(websites
            .apps
            .iter()
            .any(|(key, _, ms)| key == "activity:anonymous" && *ms == 3333));
        let anon: Vec<(i64, i64, i64)> = sqlx::query_as(
            "SELECT start_time,end_time,is_web FROM anonymous_activity ORDER BY start_time",
        )
        .fetch_all(pool)
        .await?;
        assert_eq!(
            anon,
            [
                (104333, 105222, 0),
                (106444, 109777, 1),
                (201234, 201999, 0)
            ]
        );
        Ok(())
    };
    check(target).await?;
    let expected = [
        ("anonymous", 765),
        ("anonymous", 889),
        ("anonymous_web", 3333),
        ("session", 376),
        ("web", 1329),
    ];
    check_exported_formats(from, root.path(), None, &expected).await?;
    check_exported_formats(to, root.path(), None, &expected).await?;
    check_exported_formats(to, root.path(), Some((100200, 100300)), &[("session", 376)]).await?;
    check_exported_formats(to, root.path(), Some((100499, 102222)), &[]).await?;
    let again = profile("again.csv").to_string_lossy().into_owned();
    assert_eq!(response!(to.request(export(&again)).await?, ExportCount), 5);
    let reread = response!(from.request(R::PreviewCsv(again.clone())).await?, Csv);
    assert_eq!((reread.valid_records, reread.duplicate_records), (5, 5));
    let text = fs::read_to_string(again)?;
    let mut rows = csv::Reader::from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let web = rows
        .records()
        .map(Result::unwrap)
        .find(|r| &r[0] == "web")
        .unwrap();
    let original = fs::read_to_string(&csv)?;
    let original_web = csv::Reader::from_reader(original.trim_start_matches('\u{feff}').as_bytes())
        .records()
        .map(Result::unwrap)
        .find(|r| &r[0] == "web")
        .unwrap();
    assert_eq!(web, original_web);
    let archive = profile("mixed.zip");
    to.request(R::Backup(archive.clone())).await?;
    for _ in 0..2 {
        let preview = response!(
            from.request(R::PreviewRestore(archive.to_string_lossy().into()))
                .await?,
            Restore
        );
        from.request(R::Restore {
            hash: preview.preview.hash,
            replace: false,
        })
        .await?;
        assert!(response!(from.request(R::Batches).await?, Batches).is_empty());
        check_exported_formats(from, root.path(), None, &expected).await?;
        let preview = response!(
            after_restore
                .request(R::PreviewRestore(archive.to_string_lossy().into()))
                .await?,
            Restore
        );
        after_restore
            .request(R::Restore {
                hash: preview.preview.hash,
                replace: false,
            })
            .await?;
        check(restored).await?;
    }
    for (pool, storage) in [(target, to), (restored, after_restore)] {
        let batches = response!(storage.request(R::Batches).await?, Batches);
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].total_records, 4);
        let report = response!(
            storage
                .request(R::DeleteBatch(batches[0].id.clone()))
                .await?,
            Deleted
        );
        assert_eq!(
            (
                report.deleted_exact_sessions,
                report.deleted_activity_records
            ),
            (1, 3)
        );
        let remaining:(i64,i64,String) = sqlx::query_as("SELECT (SELECT count(*) FROM web_activity_segments),(SELECT count(*) FROM import_exact_sessions),id FROM anonymous_activity").fetch_one(pool).await?;
        assert_eq!(remaining, (0, 0, "local".into()));
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM anonymous_activity")
                .fetch_one(pool)
                .await?,
            1
        );
    }
    check_exported_formats(to, root.path(), None, &[("anonymous", 765)]).await?;
    let full = profile("all-fields.csv").to_string_lossy().into_owned();
    let R::Export(mut all_fields) = export(&full) else {
        unreachable!()
    };
    all_fields.selected_fields = Some(
        patina_activity_model::views::storage::ALL_EXPORT_FIELDS
            .iter()
            .rev()
            .map(|field| (*field).to_owned())
            .collect(),
    );
    sqlx::query(
        "INSERT INTO web_favicon_cache(normalized_domain,favicon_url,updated_at)
        VALUES('docs.example.org','https://docs.example.org/icon.png',103551)",
    )
    .execute(source)
    .await?;
    let sqlite = profile("all-fields.sqlite");
    from.request(R::Export(ExportDataRequest {
        format: "sqlite".into(),
        output_path: sqlite.to_string_lossy().into_owned(),
        start_time: None,
        end_time: None,
        selected_fields: all_fields.selected_fields.clone(),
    }))
    .await?;
    let mut exported = SqliteConnection::connect_with(
        &SqliteConnectOptions::new().filename(sqlite).read_only(true),
    )
    .await?;
    assert_eq!(
        sqlx::query_scalar::<_, String>("SELECT favicon_url FROM web_activity_segments")
            .fetch_one(&mut exported)
            .await?,
        "https://docs.example.org/icon.png"
    );
    from.request(R::Export(all_fields)).await?;
    let preview = response!(to.request(R::PreviewCsv(full.clone())).await?, Csv);
    assert_eq!(preview.error_records, 0);
    sqlx::query(
        "INSERT OR REPLACE INTO web_favicon_cache(normalized_domain,favicon_url,updated_at)
        VALUES('docs.example.org','older-icon',1)",
    )
    .execute(target)
    .await?;
    to.request(R::Import {
        path: full,
        fingerprint: preview.file_fingerprint,
    })
    .await?;
    let metadata:(String,String,String,String,i64,i64) = sqlx::query_as("SELECT browser_client_id,browser_kind,browser_exe_name,f.favicon_url,w.created_at,w.updated_at
        FROM web_activity_segments w JOIN web_favicon_cache f USING(normalized_domain)").fetch_one(target).await?;
    assert_eq!(
        metadata,
        (
            "browser-1".into(),
            "edge".into(),
            "msedge.exe".into(),
            "https://docs.example.org/icon.png".into(),
            102222,
            103551
        )
    );
    Ok(())
}

#[tokio::test]
async fn portable_csv_seals_only_observed_activity_and_skips_invalid_rows() -> Result<(), Error> {
    let root = tempfile::tempdir()?;
    let profile = |name: &str| root.path().join(name);
    let database = profile("live.db");
    let pool = patina_activity::open_database(&database).await?;
    let storage = patina_activity::StorageOperations::new(
        root.path(),
        &database,
        pool.clone(),
        patina_activity::RecordingSignals::new(|| {}),
        tokio::runtime::Handle::current(),
    );
    sqlx::query(
        "INSERT INTO sessions(app_name,exe_name,start_time,end_time,duration)
        VALUES('Done','done.exe',101,501,400),('Zero','zero.exe',601,601,0),
              ('Live','live.exe',1001,NULL,NULL)",
    )
    .execute(&pool)
    .await?;
    sqlx::query(
        "INSERT INTO settings(key,value) VALUES('__tracker_last_successful_sample_ms','1901')",
    )
    .execute(&pool)
    .await?;
    sqlx::query("INSERT INTO web_activity_segments(browser_client_id,browser_kind,browser_exe_name,domain,normalized_domain,start_time,created_at,updated_at)
        VALUES('edge','edge','msedge.exe','example.org','example.org',1101,1101,1801)").execute(&pool).await?;
    sqlx::query("INSERT INTO anonymous_activity VALUES('anon',701,NULL,901,0)")
        .execute(&pool)
        .await?;
    let export = |name: &str| {
        R::Export(ExportDataRequest {
            format: "csv".into(),
            output_path: profile(name).to_string_lossy().into_owned(),
            start_time: None,
            end_time: None,
            selected_fields: None,
        })
    };
    let counts = response!(storage.request(export("live.csv")).await?, ExportPartial);
    assert_eq!((counts.written, counts.excluded), (4, 1));
    let target = profile("target.db");
    let other = patina_activity::open_database(&target).await?;
    let to = patina_activity::StorageOperations::new(
        root.path(),
        &target,
        other.clone(),
        patina_activity::RecordingSignals::new(|| {}),
        tokio::runtime::Handle::current(),
    );
    let path = profile("live.csv").to_string_lossy().into_owned();
    let original = response!(storage.request(R::PreviewCsv(path.clone())).await?, Csv);
    assert_eq!(
        (
            original.valid_records,
            original.error_records,
            original.duplicate_records
        ),
        (4, 0, 4)
    );
    let same_profile = response!(
        storage
            .request(R::Import {
                path: path.clone(),
                fingerprint: original.file_fingerprint,
            })
            .await?,
        Imported
    );
    assert_eq!(
        (
            same_profile.imported_records,
            same_profile.duplicate_records
        ),
        (0, 4)
    );
    assert!(same_profile.batch_id.is_none());
    let preview = response!(to.request(R::PreviewCsv(path.clone())).await?, Csv);
    assert_eq!(
        (
            preview.valid_records,
            preview.error_records,
            preview.duplicate_records
        ),
        (4, 0, 0)
    );
    let commit = R::Import {
        path,
        fingerprint: preview.file_fingerprint,
    };
    assert_eq!(
        response!(to.request(commit.clone()).await?, Imported).imported_records,
        4
    );
    assert_eq!(
        response!(to.request(commit).await?, Imported).duplicate_records,
        4
    );
    let ends: (i64, i64) = sqlx::query_as(
        "SELECT
        (SELECT end_time FROM import_exact_sessions WHERE exe_name='live.exe'),
        (SELECT end_time FROM web_activity_segments)",
    )
    .fetch_one(&other)
    .await?;
    assert_eq!(ends, (1901, 1801));
    sqlx::query("DELETE FROM settings WHERE key='__tracker_last_successful_sample_ms'")
        .execute(&pool)
        .await?;
    sqlx::query("UPDATE anonymous_activity SET observed_until=start_time WHERE id='anon'")
        .execute(&pool)
        .await?;
    let counts = response!(
        storage.request(export("no-sample.csv")).await?,
        ExportPartial
    );
    assert_eq!((counts.written, counts.excluded), (2, 3));
    let live: (i64, i64, i64) = sqlx::query_as(
        "SELECT
        (SELECT count(*) FROM sessions WHERE end_time IS NULL),
        (SELECT count(*) FROM web_activity_segments WHERE end_time IS NULL),
        (SELECT count(*) FROM anonymous_activity WHERE end_time IS NULL)",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(live, (1, 1, 1));
    pool.close().await;
    other.close().await;
    Ok(())
}

#[tokio::test]
async fn csv_favicons_keep_visible_images_and_ignore_anonymous_metadata() -> Result<(), Error> {
    let root = tempfile::tempdir()?;
    let db = root.path().join("patina.db");
    let pool = patina_activity::open_database(&db).await?;
    let storage = patina_activity::StorageOperations::new(
        root.path(),
        &db,
        pool.clone(),
        patina_activity::RecordingSignals::new(|| {}),
        tokio::runtime::Handle::current(),
    );
    let icon = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEUlEQVR4nGNQSDjwH4QZYAwASvQI/dnllI8AAAAASUVORK5CYII=";
    let path = root.path().join("icons.csv");
    fs::write(
        &path,
        format!(
            "record_type,start_time,duration_ms,domain,favicon_url\n\
        web,1970-01-01T00:00:01Z,500,example.org,\"{icon}\"\n\
        web,1970-01-01T00:00:02Z,500,example.org,https://example.org/new.ico\n\
        web,1970-01-01T00:00:03Z,500,example.org,\"data:image/png;base64,YmFk\"\n\
        anonymous_web,1970-01-01T00:00:04Z,500,private.test,\"{icon}\"\n"
        ),
    )?;
    let path = path.to_string_lossy().into_owned();
    let preview = response!(storage.request(R::PreviewCsv(path.clone())).await?, Csv);
    assert_eq!(preview.error_records, 0);
    let report = response!(
        storage
            .request(R::Import {
                path,
                fingerprint: preview.file_fingerprint,
            })
            .await?,
        Imported
    );
    assert_eq!(report.imported_records, 4);
    let cached: Vec<(String, String, i64)> =
        sqlx::query_as("SELECT normalized_domain,favicon_url,updated_at FROM web_favicon_cache")
            .fetch_all(&pool)
            .await?;
    assert_eq!(cached, [("example.org".to_owned(), icon.to_owned(), 1500)]);
    pool.close().await;
    Ok(())
}

#[tokio::test]
async fn csv_category_plan_uses_only_new_unassigned_unambiguous_records() -> Result<(), Error> {
    let root = tempfile::tempdir()?;
    let db = root.path().join("patina.db");
    let pool = patina_activity::open_database(&db).await?;
    let storage = patina_activity::StorageOperations::new(
        root.path(),
        &db,
        pool.clone(),
        patina_activity::RecordingSignals::new(|| {}),
        tokio::runtime::Handle::current(),
    );
    sqlx::query(r#"INSERT INTO settings(key,value) VALUES('__app_override::kept.exe','{"category":"development"}')"#)
        .execute(&pool).await?;
    sqlx::query(
        "INSERT INTO sessions(app_name,exe_name,start_time,end_time,duration)
        VALUES('Native','native.exe',1000,2000,1000)",
    )
    .execute(&pool)
    .await?;
    let file = root.path().join("categories.csv");
    fs::write(
        &file,
        concat!(
            "record_type,start_time,duration_ms,exe_name,category\n",
            "session,1970-01-01T00:00:01Z,1000,native.exe,Duplicate\n",
            "session,1970-01-01T00:00:03Z,1000,kept.exe,Unused\n",
            "session,1970-01-01T00:00:04Z,1000,multi.exe,ConflictOne\n",
            "session,1970-01-01T00:00:05Z,1000,multi.exe,ConflictTwo\n",
            "session,1970-01-01T00:00:06Z,1000,new.exe,AssignedLabel\n",
        ),
    )?;
    let path = file.to_string_lossy().into_owned();
    let preview = response!(storage.request(R::PreviewCsv(path.clone())).await?, Csv);
    assert_eq!(
        (
            preview.valid_records,
            preview.error_records,
            preview.duplicate_records
        ),
        (5, 0, 1)
    );
    assert!(!preview
        .category_candidates
        .iter()
        .any(|x| x.exe_name == "native.exe"));
    assert!(preview
        .category_candidates
        .iter()
        .any(|x| x.exe_name == "multi.exe" && x.categories.len() == 2));
    let commit = R::Import {
        path,
        fingerprint: preview.file_fingerprint,
    };
    let first = response!(storage.request(commit.clone()).await?, Imported);
    assert_eq!(first.imported_records, 4);
    assert_eq!(
        response!(storage.request(commit).await?, Imported).duplicate_records,
        5
    );
    let labels: Vec<String> = sqlx::query_scalar(
        "SELECT value FROM settings WHERE key GLOB '__category_label_override::custom:*'",
    )
    .fetch_all(&pool)
    .await?;
    assert_eq!(labels, ["AssignedLabel"]);
    let saved: (String,String,i64) = sqlx::query_as("SELECT
        (SELECT json_extract(value,'$.category') FROM settings WHERE key='__app_override::kept.exe'),
        (SELECT json_extract(value,'$.category') FROM settings WHERE key='__app_override::new.exe'),
        (SELECT count(*) FROM settings WHERE key IN ('__app_override::multi.exe','__app_override::native.exe'))")
        .fetch_one(&pool).await?;
    assert_eq!(saved.0, "development");
    assert!(saved.1.starts_with("custom:"));
    assert_eq!(saved.2, 0);
    pool.close().await;
    Ok(())
}

async fn check_exported_formats(
    storage: &patina_activity::StorageOperations,
    directory: &std::path::Path,
    range: Option<(i64, i64)>,
    expected: &[(&str, i64)],
) -> Result<(), Error> {
    use parquet::file::reader::{FileReader, SerializedFileReader};
    use parquet::record::RowAccessor;

    for format in ["markdown", "parquet", "sqlite"] {
        let path = directory.join(format!("check.{format}"));
        let request = R::ReplaceExport(ExportDataRequest {
            format: format.into(),
            output_path: path.to_string_lossy().into_owned(),
            start_time: range.map(|r| r.0),
            end_time: range.map(|r| r.1),
            selected_fields: Some(vec!["record_type".into(), "duration_ms".into()]),
        });
        assert_eq!(
            response!(storage.request(request).await?, ExportCount),
            expected.len() as u64,
            "{format} {range:?}"
        );
        let mut records: Vec<(String, i64)> = Vec::new();
        match format {
            "markdown" => {
                for line in fs::read_to_string(path)?.lines() {
                    if let Some((kind, duration)) = line
                        .strip_prefix("| ")
                        .and_then(|s| s.strip_suffix(" |"))
                        .and_then(|s| s.split_once(" | "))
                    {
                        if let Ok(ms) = duration.parse() {
                            records.push((kind.replace("\\_", "_"), ms));
                        }
                    }
                }
            }
            "parquet" => {
                for row in SerializedFileReader::new(fs::File::open(path)?)?.get_row_iter(None)? {
                    let row = row?;
                    records.push((row.get_string(0)?.clone(), row.get_long(1)?));
                }
            }
            "sqlite" => {
                let mut db = SqliteConnection::connect_with(
                    &SqliteConnectOptions::new().filename(path).read_only(true),
                )
                .await?;
                records = sqlx::query_as(
                    "SELECT record_type, duration_ms FROM sessions
                    UNION ALL SELECT record_type, duration_ms FROM web_activity_segments
                    UNION ALL SELECT record_type, duration_ms FROM anonymous_activity",
                )
                .fetch_all(&mut db)
                .await?;
                db.close().await?;
            }
            _ => unreachable!(),
        }
        records.sort();
        let actual: Vec<_> = records
            .iter()
            .map(|(kind, ms)| (kind.as_str(), *ms))
            .collect();
        assert_eq!(actual, expected, "{format} {range:?}");
    }
    Ok(())
}
