use super::{DAY, Error};
use sqlx::SqliteConnection;

pub(super) const CAPACITY: i64 = 16_384;

// Called only for the first reservation, under the same immediate writer
// transaction. A rollback (including budget denial) rolls back the claim.
pub(super) async fn claim(
    db: &mut SqliteConnection,
    key: &str,
    digest: &[u8; 32],
    request_id: &str,
    now: i64,
) -> Result<(), Error> {
    let cutoff = now.checked_sub(DAY).ok_or(Error::Invalid)?;
    // Always check this identifier even when a large expiry backlog exists.
    // NULL closed_at means an outstanding reservation or financial liability.
    sqlx::query("DELETE FROM dispatch_guards WHERE key_id=? AND digest=? AND closed_at<=?")
        .bind(key)
        .bind(digest.as_slice())
        .bind(cutoff)
        .execute(&mut *db)
        .await?;
    let duplicate: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM dispatch_guards WHERE key_id=? AND digest=?)",
    )
    .bind(key)
    .bind(digest.as_slice())
    .fetch_one(&mut *db)
    .await?;
    if duplicate {
        return Err(Error::Duplicate);
    }
    sqlx::query(
        "DELETE FROM dispatch_guards WHERE rowid IN (
            SELECT rowid FROM dispatch_guards WHERE key_id=? AND closed_at<=?
            ORDER BY closed_at LIMIT 32)",
    )
    .bind(key)
    .bind(cutoff)
    .execute(&mut *db)
    .await?;
    let inserted = sqlx::query(
        "INSERT INTO dispatch_guards(key_id,digest,request_id)
         SELECT ?,?,? WHERE (SELECT count(*) FROM dispatch_guards WHERE key_id=?) < ?",
    )
    .bind(key)
    .bind(digest.as_slice())
    .bind(request_id)
    .bind(key)
    .bind(CAPACITY)
    .execute(db)
    .await?
    .rows_affected();
    if inserted != 1 {
        return Err(Error::GuardCapacity);
    }
    Ok(())
}
