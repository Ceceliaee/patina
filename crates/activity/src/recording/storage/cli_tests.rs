use super::{ExportTarget, Storage};
use crate::data::export::write::ExportDataRequest;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use std::fs;

#[tokio::test]
async fn external_exports_select_fields_filter_private_history_and_never_replace() {
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().join("Patina");
    fs::create_dir(&profile).unwrap();
    let file = profile.join("patina.db");
    let db = crate::open_database(&file).await.unwrap();
    let storage = Storage::new(&profile, &file, db.clone());
    for statement in [
        "INSERT INTO settings(key,value) VALUES('__app_override::hidden.exe','{\"track\":false}')",
        "INSERT INTO settings(key,value) VALUES('__app_link::csrss.exe','editor.exe'),('__app_link::editor.exe','msiexec.exe')",
        "INSERT INTO sessions(app_name,exe_name,start_time,end_time,duration) VALUES('System','CSRSS.exe',100,150,50),('Installer','msiexec',150,200,50)",
        "INSERT INTO sessions(app_name,exe_name,window_title,start_time,end_time,duration) VALUES('Visible','editor.exe','Blocked',100,200,100),('Hidden','hidden.exe','Private',200,300,100),('Outside','other.exe','Later',400,500,100)",
        "INSERT INTO blocked_window_titles(app,title) VALUES('msiexec.exe','Blocked')",
        "INSERT INTO anonymous_activity(id,start_time,end_time,observed_until,is_web) VALUES('test',300,400,400,0)",
    ]{
        sqlx::query(sqlx::AssertSqlSafe(statement.to_owned())).execute(&db).await.unwrap();
    }
    let fields = ["app_name", "window_title", "duration_ms", "record_type"];
    for format in ["csv", "markdown", "parquet", "sqlite"] {
        let path = dir.path().join(format!("report.{format}"));
        let request = ExportDataRequest {
            format: format.into(),
            output_path: path.to_str().unwrap().into(),
            selected_fields: Some(fields.map(String::from).to_vec()),
            start_time: Some(100),
            end_time: Some(400),
        };
        let count = storage
            .export_file(&db, request.clone(), ExportTarget::Cli)
            .await
            .unwrap();
        assert_eq!(count.written, 2, "{format}");
        let bytes = fs::read(&path).unwrap();
        assert!(storage
            .export_file(&db, request, ExportTarget::Cli)
            .await
            .is_err());
        assert_eq!(bytes, fs::read(&path).unwrap());
        match format {
            "csv" => {
                let mut reader = csv::Reader::from_path(&path).unwrap();
                assert!(reader.headers().unwrap().iter().eq(fields));
                let rows = reader.records().collect::<Result<Vec<_>, _>>().unwrap();
                assert_eq!(rows.len(), 2);
                assert_eq!(&rows[0][0], "Visible");
                assert_eq!(&rows[0][1], "");
                assert_eq!(&rows[1][3], "anonymous");
            }
            "markdown" => {
                let s = std::str::from_utf8(&bytes).unwrap();
                assert!(s.contains("Visible") && s.contains("anonymous"));
                for secret in ["Hidden", "Private", "Blocked", "Outside", "editor.exe"] {
                    assert!(!s.contains(secret), "{secret}")
                }
            }
            "sqlite" => {
                let out =
                    crate::data::sqlite_pool::open_single_connection_sqlite_pool(&path, false)
                        .await
                        .unwrap();
                let rows: Vec<(String, Option<String>, i64)> =
                    sqlx::query_as("SELECT app_name,window_title,duration_ms FROM sessions")
                        .fetch_all(&out)
                        .await
                        .unwrap();
                assert_eq!(rows, vec![("Visible".to_owned(), None, 100)]);
                let anonymous: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM anonymous_activity WHERE record_type='anonymous'",
                )
                .fetch_one(&out)
                .await
                .unwrap();
                assert_eq!(anonymous, 1);
                let private: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM pragma_table_info('sessions') WHERE name='exe_name'",
                )
                .fetch_one(&out)
                .await
                .unwrap();
                assert_eq!(private, 0);
                out.close().await;
            }
            "parquet" => {
                use arrow::array::{Array, StringArray};
                let mut reader =
                    ParquetRecordBatchReaderBuilder::try_new(fs::File::open(&path).unwrap())
                        .unwrap()
                        .build()
                        .unwrap();
                let batch = reader.next().unwrap().unwrap();
                assert_eq!(batch.num_rows(), 2);
                assert!(batch
                    .schema()
                    .fields()
                    .iter()
                    .map(|f| f.name().as_str())
                    .eq(fields));
                let titles = batch
                    .column(1)
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .unwrap();
                assert!(titles.is_null(0) || titles.value(0).is_empty());
                let names = batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .unwrap();
                assert_eq!(names.value(0), "Visible");
                assert_ne!(names.value(1), "Hidden");
            }
            _ => unreachable!(),
        }
    }
    let entries = || fs::read_dir(dir.path()).unwrap().count();
    let before = entries();
    let invalid = ExportDataRequest {
        format: "csv".into(),
        output_path: dir.path().join("invalid.csv").to_str().unwrap().into(),
        start_time: None,
        end_time: None,
        selected_fields: Some(vec!["token".into()]),
    };
    assert!(storage
        .export_file(&db, invalid, ExportTarget::Cli)
        .await
        .is_err());
    assert_eq!(entries(), before);
    db.close().await;
}

#[tokio::test]
async fn new_export_never_clobbers_a_late_file_and_failed_replace_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("patina.db");
    let pool = crate::open_database(&file).await.unwrap();
    let storage = Storage::new(dir.path(), &file, pool.clone());
    let output = dir.path().join("report.csv");
    let mut req = ExportDataRequest {
        format: "csv".into(),
        output_path: output.to_str().unwrap().into(),
        start_time: None,
        end_time: None,
        selected_fields: None,
    };
    fs::write(&output, "original").unwrap();
    let before = fs::read_dir(dir.path()).unwrap().count();
    assert!(storage
        .export_file(&pool, req.clone(), ExportTarget::NewFile)
        .await
        .is_err());
    assert_eq!(fs::read(&output).unwrap(), b"original");
    req.selected_fields = Some(vec!["unknown".into()]);
    assert!(storage
        .export_file(&pool, req, ExportTarget::ConfirmedReplacement)
        .await
        .is_err());
    assert_eq!(fs::read(&output).unwrap(), b"original");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), before);
    pool.close().await;
}
