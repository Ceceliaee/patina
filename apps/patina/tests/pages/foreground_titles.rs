use super::*;
use chrono::Days;

pub(super) fn seed(path: &Path) -> Result<(), Error> {
    let first_day = Local::now().date_naive() - Days::new(30);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let mut conn = SqliteConnection::connect_with(&SqliteConnectOptions::new().filename(path)).await?;
        let mut tx = conn.begin().await?;
        for day in 0..30 {
            let first = (first_day + Days::new(day)).and_hms_opt(13, 0, 0).unwrap()
                .and_local_timezone(Local).earliest().ok_or("missing fixture start")?.timestamp_millis();
            sqlx::query("WITH RECURSIVE n(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM n WHERE i<399),
            records AS (SELECT ?1+i*60000 AS start,
            CASE (i+?2)%2000 WHEN 0 THEN 60000 ELSE 10000 END AS duration,
            printf('Document %04d',(i+?2)%2000) AS title FROM n)
            INSERT INTO sessions(exe_name,app_name,start_time,end_time,duration,window_title)
            SELECT 'title-editor.exe','Editor',start,start+duration,duration,title FROM records")
                .bind(first).bind(day as i64 * 400).execute(&mut *tx).await?;
        }
        for (offset, hour, minutes, title) in [(12, 8, 24, "Monthly review"), (0, 9, 48, "Archive review")] {
            let start = (first_day + Days::new(offset)).and_hms_opt(hour, 0, 0).unwrap()
                .and_local_timezone(Local).earliest().ok_or("missing marker start")?.timestamp_millis();
            let duration = minutes * 60_000i64;
            sqlx::query("INSERT INTO sessions(exe_name,app_name,start_time,end_time,duration,window_title)
                VALUES('title-editor.exe','Editor',?,?,?,?)")
                .bind(start).bind(start+duration).bind(duration).bind(title).execute(&mut *tx).await?;
        }
        sqlx::query("INSERT INTO session_title_samples(session_id,start_time,end_time,title)
            SELECT id,start_time,end_time,window_title FROM sessions WHERE exe_name='title-editor.exe'")
            .execute(&mut *tx).await?;
        tx.commit().await?;
        conn.close().await?;
        Ok::<_, Error>(())
    })
}

pub(super) fn visit(driver: &mut Driver, round: usize) -> Result<(), Error> {
    driver.visit(round, "Data", "Overview", false, Some("Data"))?;
    let monthly = "Title details ･ Monthly review ･ Editor";
    let archive = "Title details ･ Archive review ･ Editor";
    for (action, row, time) in [
        (
            "Titles",
            "Title details ･ Document 0000 ･ Editor",
            "13:00 – 13:01",
        ),
        ("Expand trend range", monthly, "08:00 – 08:24"),
        ("Shorten trend range", archive, "09:00 – 09:48"),
    ] {
        driver.visit(round, action, row, false, None)?;
        driver.visit(round, row, time, false, None)?;
        key(driver.hwnd, 27)?;
        wait("title intervals closed", || {
            driver
                .find(UIA_NamePropertyId, time)
                .is_none()
                .then_some(())
        })?;
        if row == monthly {
            let shorter = driver.ready(UIA_NamePropertyId, "Shorten trend range")?;
            activate_control(driver.hwnd, &shorter, false)?;
            wait("seven-day ranking", || {
                driver
                    .find(UIA_NamePropertyId, monthly)
                    .is_none()
                    .then_some(())
            })?;
        }
    }
    let longer = driver.ready(UIA_NamePropertyId, "Expand trend range")?;
    activate_control(driver.hwnd, &longer, false)?;
    wait("returned to seven-day ranking", || {
        driver
            .find(UIA_NamePropertyId, archive)
            .is_none()
            .then_some(())
    })?;
    driver.visit(
        round,
        "Overview",
        &format!("overview-trend-{}", Local::now().date_naive()),
        true,
        None,
    )?;
    driver.visit(round, "Today", "today-ranking-count", true, Some("Today"))?;
    driver.event("round", json!(round))
}
