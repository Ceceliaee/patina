-- Shared schema for new databases. The dedicated sandbox marker is separate.
CREATE TABLE users (
    id TEXT PRIMARY KEY,
    email_index TEXT NOT NULL UNIQUE CHECK (length(email_index)=43 AND email_index NOT GLOB '*[^A-Za-z0-9_-]*'),
    email_ciphertext TEXT NOT NULL CHECK (email_ciphertext GLOB 'v1.*.*' AND instr(email_ciphertext, '@')=0),
    created_at INTEGER NOT NULL
) STRICT;

-- A wrong key pair must fail closed, even before an email lookup misses.
CREATE TABLE privacy_keys (
    id INTEGER PRIMARY KEY CHECK (id=1),
    fingerprint TEXT NOT NULL
) STRICT;

CREATE TABLE login_codes (
    email_index TEXT NOT NULL CHECK (length(email_index)=43 AND email_index NOT GLOB '*[^A-Za-z0-9_-]*'),
    purpose TEXT NOT NULL CHECK (purpose IN ('login','delete')),
    proof TEXT NOT NULL,
    expires_at INTEGER NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (email_index, purpose)
) STRICT;

CREATE TABLE limits (
    key TEXT PRIMARY KEY,
    expires_at INTEGER NOT NULL,
    hits INTEGER NOT NULL
) STRICT;

CREATE TABLE sessions (
    digest TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id),
    kind TEXT NOT NULL CHECK (kind IN ('browser','desktop')),
    expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX sessions_by_user ON sessions(user_id);

CREATE TABLE approvals (
    challenge TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id),
    expires_at INTEGER NOT NULL,
    consumed INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX approvals_by_user ON approvals(user_id);

CREATE TABLE orders (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id),
    request_id TEXT NOT NULL,
    mode TEXT NOT NULL CHECK (mode IN ('demo','sandbox')),
    sku TEXT NOT NULL,
    subject TEXT NOT NULL,
    amount_fen INTEGER NOT NULL CHECK (amount_fen > 0),
    created_at INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','paid','closed')),
    trade_no TEXT,
    paid_at INTEGER,
    -- A signed payment notification may correct the provisional payout time.
    paid_at_from_query INTEGER NOT NULL DEFAULT 0 CHECK (paid_at_from_query IN (0, 1)),
    UNIQUE (mode, user_id, request_id),
    UNIQUE (mode, trade_no),
    CHECK (status <> 'paid' OR (trade_no IS NOT NULL AND paid_at IS NOT NULL))
) STRICT;
CREATE INDEX orders_history ON orders(user_id, mode, created_at DESC);
CREATE UNIQUE INDEX one_plugin_purchase ON orders(user_id, mode, sku)
    WHERE status IN ('pending','paid');
CREATE INDEX pending_review ON orders(mode, created_at) WHERE status='pending';

-- Keep request IDs after a refund so a retry cannot start another purchase.
CREATE TABLE checkout_requests (
    user_id TEXT NOT NULL REFERENCES users(id),
    mode TEXT NOT NULL CHECK (mode IN ('demo','sandbox')),
    request_id TEXT NOT NULL,
    order_id TEXT NOT NULL REFERENCES orders(id),
    PRIMARY KEY (user_id, mode, request_id)
) STRICT;

CREATE INDEX sessions_expiry ON sessions(expires_at);
CREATE INDEX approvals_expiry ON approvals(expires_at);
CREATE INDEX codes_expiry ON login_codes(expires_at);
CREATE INDEX limits_expiry ON limits(expires_at);

-- Only runs when the guarded account deletion succeeds. Keep the operation
-- atomic on both new databases and upgraded databases without cascading FKs.
CREATE TRIGGER delete_plugin_account BEFORE DELETE ON users
BEGIN
    DELETE FROM limits WHERE key IN (
        SELECT 'pay-sync:' || id FROM orders WHERE user_id=OLD.id
        UNION ALL SELECT 'refund:' || id FROM orders WHERE user_id=OLD.id
    );
    DELETE FROM checkout_requests WHERE user_id=OLD.id;
    DELETE FROM orders WHERE user_id=OLD.id;
    DELETE FROM approvals WHERE user_id=OLD.id;
    DELETE FROM sessions WHERE user_id=OLD.id;
    DELETE FROM login_codes WHERE email_index=OLD.email_index;
    DELETE FROM limits WHERE key IN (
        'send:' || OLD.email_index, 'hour:' || OLD.email_index, 'delete:' || OLD.email_index,
        'orders:' || OLD.id, 'query:' || OLD.id, 'approve:' || OLD.id
    );
END;
