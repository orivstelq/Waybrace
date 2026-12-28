-- A guard belongs to the entire routing schedule, including any fallback.
CREATE TABLE dispatch_guards (
    key_id TEXT NOT NULL REFERENCES gateway_keys(id),
    digest BLOB NOT NULL CHECK (length(digest) = 32),
    request_id TEXT NOT NULL UNIQUE CHECK (length(request_id) BETWEEN 1 AND 64),
    closed_at INTEGER CHECK (closed_at >= 0),
    PRIMARY KEY (key_id, digest)
) STRICT;
CREATE INDEX guard_expiry ON dispatch_guards(key_id, closed_at);

-- Both live release and startup recovery prove non-dispatch for ordinal 1.
-- Releasing a later reservation cannot clear a previous dispatch.
CREATE TRIGGER guard_release AFTER UPDATE OF state ON attempts
WHEN NEW.state='released' AND NEW.ordinal=1
BEGIN
    DELETE FROM dispatch_guards WHERE request_id=NEW.request_id;
END;

-- The retention clock starts only after the last liability closes.
CREATE TRIGGER guard_close AFTER UPDATE OF state ON attempts
WHEN NEW.state IN ('settled','reconciled')
BEGIN
    UPDATE dispatch_guards SET closed_at=NEW.finalized_at
    WHERE request_id=NEW.request_id AND NOT EXISTS (
        SELECT 1 FROM attempts WHERE request_id=NEW.request_id
        AND state IN ('reserved','dispatched','uncertain')
    );
END;

-- Revocation is permanent. Financial history and tenant bindings survive.
CREATE TRIGGER guard_revoke AFTER UPDATE OF revoked_at ON gateway_keys
WHEN NEW.revoked_at IS NOT NULL
BEGIN
    DELETE FROM dispatch_guards WHERE key_id=NEW.id;
END;
