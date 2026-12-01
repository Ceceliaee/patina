DROP TRIGGER IF EXISTS trg_read_model_sessions_insert;
CREATE TRIGGER trg_read_model_sessions_insert
AFTER INSERT ON sessions
WHEN TRIM(NEW.exe_name) <> ''
BEGIN
    UPDATE read_model_revision
    SET source_revision = source_revision + 1,
        updated_at_ms = MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000)
    WHERE id = 1;
    INSERT INTO app_catalog_dirty_keys(app_key, generation, reason, created_at_ms)
    VALUES (
        CASE
            WHEN LOWER(TRIM(NEW.exe_name, ' "')) LIKE '%.%' THEN LOWER(TRIM(NEW.exe_name, ' "'))
            ELSE LOWER(TRIM(NEW.exe_name, ' "')) || '.exe'
        END,
        (SELECT source_revision FROM read_model_revision WHERE id = 1),
        'native_insert',
        MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000)
    )
    ON CONFLICT(app_key) DO UPDATE SET
        generation = excluded.generation,
        reason = excluded.reason,
        created_at_ms = excluded.created_at_ms;
    INSERT INTO activity_summary_dirty_ranges(start_ms, end_ms, generation, reason, created_at_ms)
    VALUES (
        NEW.start_time - (((NEW.start_time % 3600000) + 3600000) % 3600000),
        MAX(NEW.start_time + 1, COALESCE(NEW.end_time, NEW.start_time + 1))
          + ((3600000 - (((MAX(NEW.start_time + 1, COALESCE(NEW.end_time, NEW.start_time + 1)) % 3600000) + 3600000) % 3600000)) % 3600000),
        (SELECT source_revision FROM read_model_revision WHERE id = 1),
        'native_insert',
        MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000)
    );
END;

DROP TRIGGER IF EXISTS trg_read_model_sessions_update;
CREATE TRIGGER trg_read_model_sessions_update
AFTER UPDATE OF app_name, exe_name, window_title, start_time, end_time, duration ON sessions
WHEN OLD.app_name IS NOT NEW.app_name
  OR OLD.exe_name IS NOT NEW.exe_name
  OR OLD.window_title IS NOT NEW.window_title
  OR OLD.start_time IS NOT NEW.start_time
  OR OLD.end_time IS NOT NEW.end_time
  OR OLD.duration IS NOT NEW.duration
BEGIN
    UPDATE read_model_revision
    SET source_revision = source_revision + 1,
        updated_at_ms = MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000)
    WHERE id = 1;
    INSERT INTO app_catalog_dirty_keys(app_key, generation, reason, created_at_ms)
    SELECT app_key, (SELECT source_revision FROM read_model_revision WHERE id = 1),
           'native_update', MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000)
    FROM (
        SELECT CASE WHEN LOWER(TRIM(OLD.exe_name, ' "')) LIKE '%.%'
                    THEN LOWER(TRIM(OLD.exe_name, ' "'))
                    ELSE LOWER(TRIM(OLD.exe_name, ' "')) || '.exe' END AS app_key
        UNION
        SELECT CASE WHEN LOWER(TRIM(NEW.exe_name, ' "')) LIKE '%.%'
                    THEN LOWER(TRIM(NEW.exe_name, ' "'))
                    ELSE LOWER(TRIM(NEW.exe_name, ' "')) || '.exe' END
    ) WHERE TRIM(app_key) <> '' AND app_key <> '.exe'
    ON CONFLICT(app_key) DO UPDATE SET
        generation = excluded.generation,
        reason = excluded.reason,
        created_at_ms = excluded.created_at_ms;
    INSERT INTO activity_summary_dirty_ranges(start_ms, end_ms, generation, reason, created_at_ms)
    VALUES (
        MIN(OLD.start_time, NEW.start_time)
          - (((MIN(OLD.start_time, NEW.start_time) % 3600000) + 3600000) % 3600000),
        MAX(MAX(OLD.start_time + 1, COALESCE(OLD.end_time, OLD.start_time + 1)),
            MAX(NEW.start_time + 1, COALESCE(NEW.end_time, NEW.start_time + 1)))
          + ((3600000 - (((MAX(MAX(OLD.start_time + 1, COALESCE(OLD.end_time, OLD.start_time + 1)),
                                  MAX(NEW.start_time + 1, COALESCE(NEW.end_time, NEW.start_time + 1))) % 3600000)
                                 + 3600000) % 3600000)) % 3600000),
        (SELECT source_revision FROM read_model_revision WHERE id = 1),
        'native_update',
        MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000)
    );
END;

DROP TRIGGER IF EXISTS trg_read_model_sessions_delete;
CREATE TRIGGER trg_read_model_sessions_delete
AFTER DELETE ON sessions
WHEN TRIM(OLD.exe_name) <> ''
BEGIN
    UPDATE read_model_revision
    SET source_revision = source_revision + 1,
        updated_at_ms = MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000)
    WHERE id = 1;
    INSERT INTO app_catalog_dirty_keys(app_key, generation, reason, created_at_ms)
    VALUES (
        CASE WHEN LOWER(TRIM(OLD.exe_name, ' "')) LIKE '%.%'
             THEN LOWER(TRIM(OLD.exe_name, ' "'))
             ELSE LOWER(TRIM(OLD.exe_name, ' "')) || '.exe' END,
        (SELECT source_revision FROM read_model_revision WHERE id = 1),
        'native_delete',
        MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000)
    )
    ON CONFLICT(app_key) DO UPDATE SET
        generation = excluded.generation,
        reason = excluded.reason,
        created_at_ms = excluded.created_at_ms;
    INSERT INTO activity_summary_dirty_ranges(start_ms, end_ms, generation, reason, created_at_ms)
    VALUES (
        OLD.start_time - (((OLD.start_time % 3600000) + 3600000) % 3600000),
        MAX(OLD.start_time + 1, COALESCE(OLD.end_time, OLD.start_time + 1))
          + ((3600000 - (((MAX(OLD.start_time + 1, COALESCE(OLD.end_time, OLD.start_time + 1)) % 3600000) + 3600000) % 3600000)) % 3600000),
        (SELECT source_revision FROM read_model_revision WHERE id = 1),
        'native_delete',
        MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000)
    );
END;

DROP TRIGGER IF EXISTS trg_read_model_exact_insert;
CREATE TRIGGER trg_read_model_exact_insert
AFTER INSERT ON import_exact_sessions
WHEN TRIM(NEW.exe_name) <> ''
BEGIN
    UPDATE read_model_revision SET source_revision = source_revision + 1,
        updated_at_ms = MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000) WHERE id = 1;
    INSERT INTO app_catalog_dirty_keys(app_key, generation, reason, created_at_ms)
    VALUES (CASE WHEN LOWER(TRIM(NEW.exe_name, ' "')) LIKE '%.%'
                 THEN LOWER(TRIM(NEW.exe_name, ' "'))
                 ELSE LOWER(TRIM(NEW.exe_name, ' "')) || '.exe' END,
            (SELECT source_revision FROM read_model_revision WHERE id = 1),
            'import_exact_insert', MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000))
    ON CONFLICT(app_key) DO UPDATE SET generation = excluded.generation,
        reason = excluded.reason, created_at_ms = excluded.created_at_ms;
    INSERT INTO activity_summary_dirty_ranges(start_ms, end_ms, generation, reason, created_at_ms)
    VALUES (NEW.start_time - (((NEW.start_time % 3600000) + 3600000) % 3600000),
            NEW.end_time + ((3600000 - (((NEW.end_time % 3600000) + 3600000) % 3600000)) % 3600000),
            (SELECT source_revision FROM read_model_revision WHERE id = 1),
            'import_exact_insert', MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000));
END;

DROP TRIGGER IF EXISTS trg_read_model_exact_update;
CREATE TRIGGER trg_read_model_exact_update
AFTER UPDATE OF app_name, exe_name, window_title, start_time, end_time, duration, batch_id ON import_exact_sessions
WHEN OLD.app_name IS NOT NEW.app_name OR OLD.exe_name IS NOT NEW.exe_name
  OR OLD.window_title IS NOT NEW.window_title
  OR OLD.start_time IS NOT NEW.start_time OR OLD.end_time IS NOT NEW.end_time
  OR OLD.duration IS NOT NEW.duration OR OLD.batch_id IS NOT NEW.batch_id
BEGIN
    UPDATE read_model_revision SET source_revision = source_revision + 1,
        updated_at_ms = MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000) WHERE id = 1;
    INSERT INTO app_catalog_dirty_keys(app_key, generation, reason, created_at_ms)
    SELECT app_key, (SELECT source_revision FROM read_model_revision WHERE id = 1),
           'import_exact_update', MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000)
    FROM (
        SELECT CASE WHEN LOWER(TRIM(OLD.exe_name, ' "')) LIKE '%.%'
                    THEN LOWER(TRIM(OLD.exe_name, ' "')) ELSE LOWER(TRIM(OLD.exe_name, ' "')) || '.exe' END app_key
        UNION
        SELECT CASE WHEN LOWER(TRIM(NEW.exe_name, ' "')) LIKE '%.%'
                    THEN LOWER(TRIM(NEW.exe_name, ' "')) ELSE LOWER(TRIM(NEW.exe_name, ' "')) || '.exe' END
    ) WHERE TRIM(app_key) <> '' AND app_key <> '.exe'
    ON CONFLICT(app_key) DO UPDATE SET generation = excluded.generation,
        reason = excluded.reason, created_at_ms = excluded.created_at_ms;
    INSERT INTO activity_summary_dirty_ranges(start_ms, end_ms, generation, reason, created_at_ms)
    VALUES (MIN(OLD.start_time, NEW.start_time)
              - (((MIN(OLD.start_time, NEW.start_time) % 3600000) + 3600000) % 3600000),
            MAX(OLD.end_time, NEW.end_time)
              + ((3600000 - (((MAX(OLD.end_time, NEW.end_time) % 3600000) + 3600000) % 3600000)) % 3600000),
            (SELECT source_revision FROM read_model_revision WHERE id = 1),
            'import_exact_update', MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000));
END;

DROP TRIGGER IF EXISTS trg_read_model_exact_delete;
CREATE TRIGGER trg_read_model_exact_delete
AFTER DELETE ON import_exact_sessions
WHEN TRIM(OLD.exe_name) <> ''
BEGIN
    UPDATE read_model_revision SET source_revision = source_revision + 1,
        updated_at_ms = MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000) WHERE id = 1;
    INSERT INTO app_catalog_dirty_keys(app_key, generation, reason, created_at_ms)
    VALUES (CASE WHEN LOWER(TRIM(OLD.exe_name, ' "')) LIKE '%.%'
                 THEN LOWER(TRIM(OLD.exe_name, ' "')) ELSE LOWER(TRIM(OLD.exe_name, ' "')) || '.exe' END,
            (SELECT source_revision FROM read_model_revision WHERE id = 1),
            'import_exact_delete', MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000))
    ON CONFLICT(app_key) DO UPDATE SET generation = excluded.generation,
        reason = excluded.reason, created_at_ms = excluded.created_at_ms;
    INSERT INTO activity_summary_dirty_ranges(start_ms, end_ms, generation, reason, created_at_ms)
    VALUES (OLD.start_time - (((OLD.start_time % 3600000) + 3600000) % 3600000),
            OLD.end_time + ((3600000 - (((OLD.end_time % 3600000) + 3600000) % 3600000)) % 3600000),
            (SELECT source_revision FROM read_model_revision WHERE id = 1),
            'import_exact_delete', MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000));
END;

DROP TRIGGER IF EXISTS trg_read_model_bucket_insert;
CREATE TRIGGER trg_read_model_bucket_insert
AFTER INSERT ON import_time_buckets
WHEN TRIM(NEW.exe_name) <> ''
BEGIN
    UPDATE read_model_revision SET source_revision = source_revision + 1,
        updated_at_ms = MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000) WHERE id = 1;
    INSERT INTO app_catalog_dirty_keys(app_key, generation, reason, created_at_ms)
    VALUES (CASE WHEN LOWER(TRIM(NEW.exe_name, ' "')) LIKE '%.%'
                 THEN LOWER(TRIM(NEW.exe_name, ' "')) ELSE LOWER(TRIM(NEW.exe_name, ' "')) || '.exe' END,
            (SELECT source_revision FROM read_model_revision WHERE id = 1),
            'import_bucket_insert', MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000))
    ON CONFLICT(app_key) DO UPDATE SET generation = excluded.generation,
        reason = excluded.reason, created_at_ms = excluded.created_at_ms;
    INSERT INTO activity_summary_dirty_ranges(start_ms, end_ms, generation, reason, created_at_ms)
    VALUES (NEW.bucket_start_time - (((NEW.bucket_start_time % 3600000) + 3600000) % 3600000),
            NEW.bucket_start_time - (((NEW.bucket_start_time % 3600000) + 3600000) % 3600000) + 3600000,
            (SELECT source_revision FROM read_model_revision WHERE id = 1),
            'import_bucket_insert', MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000));
END;

DROP TRIGGER IF EXISTS trg_read_model_bucket_update;
CREATE TRIGGER trg_read_model_bucket_update
AFTER UPDATE OF app_name, exe_name, bucket_start_time, duration, batch_id ON import_time_buckets
WHEN OLD.app_name IS NOT NEW.app_name OR OLD.exe_name IS NOT NEW.exe_name
  OR OLD.bucket_start_time IS NOT NEW.bucket_start_time OR OLD.duration IS NOT NEW.duration
  OR OLD.batch_id IS NOT NEW.batch_id
BEGIN
    UPDATE read_model_revision SET source_revision = source_revision + 1,
        updated_at_ms = MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000) WHERE id = 1;
    INSERT INTO app_catalog_dirty_keys(app_key, generation, reason, created_at_ms)
    SELECT app_key, (SELECT source_revision FROM read_model_revision WHERE id = 1),
           'import_bucket_update', MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000)
    FROM (
        SELECT CASE WHEN LOWER(TRIM(OLD.exe_name, ' "')) LIKE '%.%'
                    THEN LOWER(TRIM(OLD.exe_name, ' "')) ELSE LOWER(TRIM(OLD.exe_name, ' "')) || '.exe' END app_key
        UNION
        SELECT CASE WHEN LOWER(TRIM(NEW.exe_name, ' "')) LIKE '%.%'
                    THEN LOWER(TRIM(NEW.exe_name, ' "')) ELSE LOWER(TRIM(NEW.exe_name, ' "')) || '.exe' END
    ) WHERE TRIM(app_key) <> '' AND app_key <> '.exe'
    ON CONFLICT(app_key) DO UPDATE SET generation = excluded.generation,
        reason = excluded.reason, created_at_ms = excluded.created_at_ms;
    INSERT INTO activity_summary_dirty_ranges(start_ms, end_ms, generation, reason, created_at_ms)
    VALUES (MIN(OLD.bucket_start_time, NEW.bucket_start_time)
              - (((MIN(OLD.bucket_start_time, NEW.bucket_start_time) % 3600000) + 3600000) % 3600000),
            MAX(OLD.bucket_start_time, NEW.bucket_start_time)
              - (((MAX(OLD.bucket_start_time, NEW.bucket_start_time) % 3600000) + 3600000) % 3600000) + 3600000,
            (SELECT source_revision FROM read_model_revision WHERE id = 1),
            'import_bucket_update', MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000));
END;

DROP TRIGGER IF EXISTS trg_read_model_bucket_delete;
CREATE TRIGGER trg_read_model_bucket_delete
AFTER DELETE ON import_time_buckets
WHEN TRIM(OLD.exe_name) <> ''
BEGIN
    UPDATE read_model_revision SET source_revision = source_revision + 1,
        updated_at_ms = MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000) WHERE id = 1;
    INSERT INTO app_catalog_dirty_keys(app_key, generation, reason, created_at_ms)
    VALUES (CASE WHEN LOWER(TRIM(OLD.exe_name, ' "')) LIKE '%.%'
                 THEN LOWER(TRIM(OLD.exe_name, ' "')) ELSE LOWER(TRIM(OLD.exe_name, ' "')) || '.exe' END,
            (SELECT source_revision FROM read_model_revision WHERE id = 1),
            'import_bucket_delete', MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000))
    ON CONFLICT(app_key) DO UPDATE SET generation = excluded.generation,
        reason = excluded.reason, created_at_ms = excluded.created_at_ms;
    INSERT INTO activity_summary_dirty_ranges(start_ms, end_ms, generation, reason, created_at_ms)
    VALUES (OLD.bucket_start_time - (((OLD.bucket_start_time % 3600000) + 3600000) % 3600000),
            OLD.bucket_start_time - (((OLD.bucket_start_time % 3600000) + 3600000) % 3600000) + 3600000,
            (SELECT source_revision FROM read_model_revision WHERE id = 1),
            'import_bucket_delete', MAX(0, CAST(strftime('%s', 'now') AS INTEGER) * 1000));
END;
