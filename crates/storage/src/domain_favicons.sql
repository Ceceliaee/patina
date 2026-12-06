DELETE FROM web_favicon_cache WHERE trim(favicon_url) = '';
WITH ranked AS (
    SELECT id, row_number() OVER (
        PARTITION BY normalized_domain ORDER BY updated_at DESC, id DESC
    ) AS position
    FROM web_activity_segments WHERE trim(favicon_url) <> ''
)
INSERT INTO web_favicon_cache(normalized_domain, favicon_url, updated_at)
SELECT s.normalized_domain, s.favicon_url, s.updated_at
FROM ranked JOIN web_activity_segments s ON s.id = ranked.id WHERE position = 1
ON CONFLICT(normalized_domain) DO UPDATE SET
    favicon_url = excluded.favicon_url, updated_at = excluded.updated_at
WHERE excluded.updated_at > web_favicon_cache.updated_at;

UPDATE web_activity_segments SET favicon_url = NULL WHERE favicon_url IS NOT NULL;

CREATE VIEW web_activity_with_favicons AS
SELECT s.id, s.browser_client_id, s.browser_kind, s.browser_exe_name, s.domain,
       s.normalized_domain, s.url, s.title, f.favicon_url, s.start_time, s.end_time,
       s.duration, s.source, s.created_at, s.updated_at
FROM web_activity_segments s LEFT JOIN web_favicon_cache f USING(normalized_domain);
