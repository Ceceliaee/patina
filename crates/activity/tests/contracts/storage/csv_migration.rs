use super::*;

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
        let request = R::Export(ExportDataRequest {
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
