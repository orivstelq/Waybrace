use super::{Error, Ledger, LedgerConfig, Scope, Summary, exposure, unix_time};
use sqlx::{Connection, SqliteConnection};

// Bind all existing members in one transaction, including any explicitly
// listed, previously revoked keys. IDs for future key creation are allowed.
// Never accept a partial mapping or infer membership from key naming.
pub(super) async fn configure(
    connection: &mut SqliteConnection,
    config: &LedgerConfig,
) -> Result<(), Error> {
    let mut tx = connection.begin_with("BEGIN IMMEDIATE").await?;
    if !config.pooled() {
        let previous: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM tenant_keys)")
            .fetch_one(&mut *tx)
            .await?;
        if previous {
            return Err(Error::TenantConflict);
        }
    } else {
        check_members(&mut tx, config, true).await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn check_members(
    connection: &mut SqliteConnection,
    config: &LedgerConfig,
    enroll: bool,
) -> Result<(), Error> {
    let members = config.tenant_keys();
    let ids = serde_json::to_string(&members).map_err(|_| Error::Invalid)?;
    // Up to 64 active IDs plus at most 1024 configured IDs. Do not read
    // the history of every revoked key into memory on each restart.
    let existing: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT g.id, t.tenant_id FROM gateway_keys g
         LEFT JOIN tenant_keys t ON t.key_id=g.id
         WHERE g.revoked_at IS NULL OR g.id IN (SELECT key FROM json_each(?))
         LIMIT 1089",
    )
    .bind(ids)
    .fetch_all(&mut *connection)
    .await?;
    if existing.len() > 1088 {
        return Err(Error::TenantConflict);
    }
    let now = unix_time();
    for (key, stored) in existing {
        let &tenant = members.get(key.as_str()).ok_or(Error::TenantConflict)?;
        match stored {
            None if enroll => bind(connection, &key, tenant, now).await?,
            Some(previous) if previous == tenant => {}
            _ => return Err(Error::TenantConflict),
        }
    }
    Ok(())
}

pub(super) async fn bind(
    connection: &mut SqliteConnection,
    key: &str,
    tenant: &str,
    now: i64,
) -> Result<(), Error> {
    sqlx::query("INSERT INTO tenant_keys(key_id,tenant_id,bound_at) VALUES(?,?,?)")
        .bind(key)
        .bind(tenant)
        .bind(now)
        .execute(connection)
        .await?;
    Ok(())
}

impl Ledger {
    pub(crate) async fn tenant_summary(&self, tenant: &str, now: i64) -> Result<Summary, Error> {
        let limit = self.config.tenant_limit(tenant).ok_or(Error::Missing)?;
        let mut tx = self.pool.begin().await?;
        // Read-only commands cannot enroll new members. Refuse to display a
        // summary computed with proposed membership and historical balances.
        check_members(&mut tx, &self.config, false).await?;
        let day = super::current_day(&mut tx, now).await?;
        let totals = exposure(&mut tx, day, Scope::Tenant(tenant)).await?;
        tx.commit().await?;
        Ok(Summary::new(format!("tenant:{tenant}"), day, limit, totals))
    }
}
