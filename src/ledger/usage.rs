use super::{Error, Ledger, RateCard, Unresolved, UsageEvidence};
use serde::Serialize;
use sqlx::{FromRow, Row};

#[derive(Serialize)]
pub(crate) struct UsageRow {
    #[serde(flatten)]
    attempt: Unresolved,
    tenant_id: Option<String>,
    tenant_bound_at: Option<i64>,
    tenant_limit_micro: Option<i64>,
    instance_limit_micro: i64,
    key_limit_micro: i64,
    rates: RateCard,
    input_estimate: i64,
    output_allowance: i64,
    evidence: Option<UsageEvidence>,
    charge_micro: Option<i64>,
    reserved_at: i64,
    dispatched_at: Option<i64>,
    finalized_at: Option<i64>,
    reconciliation_reason: Option<String>,
}

impl Ledger {
    pub(crate) async fn usage(&self, after: &str, limit: u32) -> Result<Vec<UsageRow>, Error> {
        if after.len() > 100 || !(1..=200).contains(&limit) {
            return Err(Error::Invalid);
        }
        let rows = sqlx::query(
            "SELECT a.id, a.request_id, a.ordinal, a.key_id, a.target, a.provider, a.model,
                    a.day AS day_utc, a.pricing_revision, a.evidence_kind, a.reserved_micro,
                    a.state, a.instance_limit_micro, a.key_limit_micro, a.rates, a.input_estimate,
                    a.output_allowance, a.evidence, a.charge_micro, a.reserved_at, a.dispatched_at,
                    a.finalized_at, k.tenant_id, k.bound_at, b.limit_micro, j.reason
             FROM attempts a
             LEFT JOIN tenant_keys k ON k.key_id=a.key_id
             LEFT JOIN tenant_admissions b ON b.attempt_id=a.id
             LEFT JOIN ledger_journal j ON j.attempt_id=a.id AND j.event='reconcile'
             WHERE a.id>? ORDER BY a.id LIMIT ?",
        )
        .bind(after)
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| {
                // Decode into the same closed set of fields used by settlement.
                // Never pass arbitrary JSON from storage through to a report.
                let rates =
                    serde_json::from_str(row.try_get("rates")?).map_err(|_| Error::Invalid)?;
                let evidence = row
                    .try_get::<Option<&str>, _>("evidence")?
                    .map(serde_json::from_str)
                    .transpose()
                    .map_err(|_| Error::Invalid)?;
                Ok(UsageRow {
                    attempt: Unresolved::from_row(row)?,
                    tenant_id: row.try_get("tenant_id")?,
                    tenant_bound_at: row.try_get("bound_at")?,
                    tenant_limit_micro: row.try_get("limit_micro")?,
                    instance_limit_micro: row.try_get("instance_limit_micro")?,
                    key_limit_micro: row.try_get("key_limit_micro")?,
                    rates,
                    input_estimate: row.try_get("input_estimate")?,
                    output_allowance: row.try_get("output_allowance")?,
                    evidence,
                    charge_micro: row.try_get("charge_micro")?,
                    reserved_at: row.try_get("reserved_at")?,
                    dispatched_at: row.try_get("dispatched_at")?,
                    finalized_at: row.try_get("finalized_at")?,
                    reconciliation_reason: row.try_get("reason")?,
                })
            })
            .collect()
    }
}
