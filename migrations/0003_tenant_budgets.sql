-- A key may join a pool once. Revocation never transfers its past liabilities.
CREATE TABLE tenant_keys (
    key_id TEXT PRIMARY KEY REFERENCES gateway_keys(id),
    tenant_id TEXT NOT NULL CHECK (length(tenant_id) BETWEEN 1 AND 64),
    bound_at INTEGER NOT NULL CHECK (bound_at >= 0)
) STRICT;
CREATE INDEX tenant_members ON tenant_keys(tenant_id, key_id);
CREATE TRIGGER tenant_keys_no_update BEFORE UPDATE ON tenant_keys
BEGIN
    SELECT RAISE(ABORT, 'immutable tenant binding');
END;
CREATE TRIGGER tenant_keys_no_delete BEFORE DELETE ON tenant_keys
BEGIN
    SELECT RAISE(ABORT, 'immutable tenant binding');
END;

-- Keep the exact pool ceiling at admission without rewriting earlier attempts.
CREATE TABLE tenant_admissions (
    attempt_id TEXT PRIMARY KEY REFERENCES attempts(id),
    limit_micro INTEGER NOT NULL CHECK (limit_micro >= 0)
) STRICT;
