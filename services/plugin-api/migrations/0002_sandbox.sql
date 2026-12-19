-- Only apply to the dedicated plugin sandbox. Never infer the database
-- environment from the requesting Worker or claim a database at runtime.
CREATE TABLE plugin_environment (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    mode TEXT NOT NULL CHECK (mode = 'sandbox')
) STRICT;

INSERT INTO plugin_environment(id, mode)
VALUES (1, CASE WHEN EXISTS (SELECT 1 FROM orders WHERE mode <> 'sandbox')
                THEN 'mixed' ELSE 'sandbox' END);
