//! Static sign-in shell and bounded, credential-free projections of operator data.
use super::{
    Bytes, Ledger, Response, Serialize, SqlitePool, StatusCode, Target, json, response, unix_time,
};

pub(super) fn asset(path: &str) -> Option<Response> {
    let (mime, body): (&'static str, &'static [u8]) = match path {
        "/console/" => (
            "text/html; charset=utf-8",
            include_bytes!("../console/index.html"),
        ),
        "/console/app.js" => ("text/javascript", include_bytes!("../console/app.js")),
        "/console/inspect.js" => (
            "text/javascript",
            include_bytes!("../../../site/inspect.js"),
        ),
        "/console/style.css" => ("text/css", include_bytes!("../../../site/style.css")),
        "/console/favicon.svg" => (
            "image/svg+xml",
            include_bytes!("../../../site/brand/favicon.svg"),
        ),
        _ => return None,
    };
    Some(response(StatusCode::OK, mime, Bytes::from_static(body)))
}

pub(super) fn routes(policy: &crate::policy::Snapshot, targets: &[Target]) -> Response {
    let aliases: Vec<_> = policy
        .models
        .iter()
        .map(|(name, alias)| {
            let routes: Vec<_> = alias
                .routes
                .iter()
                .map(|route| {
                    serde_json::json!({"target": targets.get(route.target.0).map(|t| &t.name),
                "model":route.model, "weight_bps":route.weight_bps})
                })
                .collect();
            serde_json::json!({"alias": name, "routes": routes})
        })
        .collect();
    json(&serde_json::json!({"revision":policy.revision,"aliases":aliases, "targets":targets}))
}

#[derive(Serialize, sqlx::FromRow)]
struct Key {
    id: String,
    aliases: String,
    rate: i64,
    burst: i64,
    concurrency: i64,
    revoked_at: Option<i64>,
}

fn unavailable() -> Response {
    response(StatusCode::SERVICE_UNAVAILABLE, "text/plain", Bytes::new())
}

pub(super) async fn keys(pool: &SqlitePool, ledger: &Ledger, after: &str) -> Response {
    let Some(after) = (if after.is_empty() {
        Some("")
    } else {
        after.strip_prefix("after-")
    }) else {
        return response(StatusCode::BAD_REQUEST, "text/plain", Bytes::new());
    };
    if !after.is_empty() && !crate::config::identifier(after, 64) {
        return response(StatusCode::BAD_REQUEST, "text/plain", Bytes::new());
    }
    let Ok(rows) = sqlx::query_as::<_, Key>(
        "SELECT id, aliases, rate, burst, concurrency, revoked_at FROM gateway_keys
        WHERE id > ? ORDER BY id LIMIT 17",
    )
    .bind(after)
    .fetch_all(pool)
    .await
    else {
        return unavailable();
    };
    let more = rows.len() > 16;
    let mut keys = Vec::new();
    let now = unix_time();
    for key in rows.into_iter().take(16) {
        let Ok(budget) = ledger.summary_from(pool, Some(&key.id), now).await else {
            return unavailable();
        };
        keys.push(serde_json::json!({"key": key, "budget":budget}));
    }
    json(&serde_json::json!({"keys":keys, "more":more}))
}

#[derive(Serialize, sqlx::FromRow)]
struct Pending {
    id: String,
    request_id: String,
    target: String,
    state: String,
    pricing_revision: String,
    reserved_micro: i64,
}

pub(super) async fn unresolved(pool: &SqlitePool) -> Response {
    match sqlx::query_as::<_, Pending>(
        "SELECT id, request_id, target, state, pricing_revision, reserved_micro FROM attempts
         WHERE state IN ('dispatched','uncertain') ORDER BY id LIMIT 50",
    )
    .fetch_all(pool)
    .await
    {
        Ok(rows) => json(&rows),
        Err(_) => unavailable(),
    }
}
