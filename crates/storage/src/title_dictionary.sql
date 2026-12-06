CREATE TABLE title_dictionary (
    id INTEGER PRIMARY KEY,
    title TEXT NOT NULL COLLATE BINARY UNIQUE
);
CREATE TABLE session_title_intervals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    title_id INTEGER NOT NULL REFERENCES title_dictionary(id),
    start_time INTEGER NOT NULL,
    end_time INTEGER
);
INSERT INTO title_dictionary(title)
SELECT DISTINCT title COLLATE BINARY FROM session_title_samples ORDER BY title COLLATE BINARY;
INSERT INTO session_title_intervals(id,session_id,title_id,start_time,end_time)
SELECT s.id,s.session_id,d.id,s.start_time,s.end_time
FROM session_title_samples s JOIN title_dictionary d ON d.title=s.title ORDER BY s.id;
UPDATE sqlite_sequence SET seq = max(seq,coalesce(
    (SELECT seq FROM sqlite_sequence WHERE name='session_title_samples'),0))
WHERE name='session_title_intervals';
DROP TABLE session_title_samples;
CREATE INDEX idx_session_title_samples_session_time ON session_title_intervals(session_id,start_time);
CREATE INDEX idx_session_title_samples_time ON session_title_intervals(start_time,end_time);
CREATE INDEX idx_session_title_intervals_title ON session_title_intervals(title_id);

CREATE VIEW session_title_samples AS
SELECT s.id,s.session_id,d.title,s.start_time,s.end_time
FROM session_title_intervals s LEFT JOIN title_dictionary d ON d.id=s.title_id;
CREATE TRIGGER title_sample_insert INSTEAD OF INSERT ON session_title_samples BEGIN
    INSERT INTO title_dictionary(title) VALUES(NEW.title) ON CONFLICT(title) DO NOTHING;
    INSERT INTO session_title_intervals(id,session_id,title_id,start_time,end_time)
    VALUES(NEW.id,NEW.session_id,(SELECT id FROM title_dictionary WHERE title=NEW.title),NEW.start_time,NEW.end_time);
END;
CREATE TRIGGER title_sample_update INSTEAD OF UPDATE ON session_title_samples BEGIN
    INSERT INTO title_dictionary(title) SELECT NEW.title WHERE NEW.title IS NOT OLD.title
    ON CONFLICT(title) DO NOTHING;
    UPDATE session_title_intervals SET id=NEW.id, session_id=NEW.session_id,
        title_id=CASE WHEN NEW.title IS OLD.title THEN title_id ELSE
            (SELECT id FROM title_dictionary WHERE title=NEW.title) END,
        start_time=NEW.start_time,end_time=NEW.end_time WHERE id=OLD.id;
END;
CREATE TRIGGER title_sample_delete INSTEAD OF DELETE ON session_title_samples BEGIN
    DELETE FROM session_title_intervals WHERE id=OLD.id;
END;
CREATE TRIGGER title_reference_remove AFTER DELETE ON session_title_intervals BEGIN
    DELETE FROM title_dictionary WHERE id=OLD.title_id
      AND NOT EXISTS (SELECT 1 FROM session_title_intervals WHERE title_id=OLD.title_id);
END;
CREATE TRIGGER title_reference_change AFTER UPDATE OF title_id ON session_title_intervals
WHEN NEW.title_id<>OLD.title_id BEGIN
    DELETE FROM title_dictionary WHERE id=OLD.title_id
      AND NOT EXISTS (SELECT 1 FROM session_title_intervals WHERE title_id=OLD.title_id);
END;

CREATE TABLE storage_compaction (id INTEGER PRIMARY KEY CHECK(id=1));
INSERT INTO storage_compaction SELECT 1 WHERE EXISTS (SELECT 1 FROM sessions)
    OR EXISTS (SELECT 1 FROM web_activity_segments);
