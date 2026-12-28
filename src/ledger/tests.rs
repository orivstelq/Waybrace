mod exposure_bench;

use super::*;
use crate::{config, provider::ProviderKind};
use std::sync::Arc;
use tempfile::TempDir;
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    net::TcpListener,
    process::Command,
    sync::Barrier,
};

const REQUEST: &str = "wb-00000000000000000000000000000001-0000000000000001";
const MOCK_TOKEN: &str = concat!(
    "wb_mock_",
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
);
const GATEWAY_TOKEN: &str = concat!(
    "wb_dev_",
    "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210"
);

fn private_directory() -> TempDir {
    use std::os::unix::fs::PermissionsExt;
    let template = std::fs::Permissions::from_mode(0o700);
    tempfile::Builder::new()
        .permissions(template)
        .tempdir()
        .unwrap()
}

fn fixture_text(
    listener: std::net::SocketAddr,
    mock: std::net::SocketAddr,
    instance: i64,
    key: i64,
) -> String {
    use sha2::{Digest, Sha256};
    let digest: String = Sha256::digest(GATEWAY_TOKEN.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!(
        r#"
version=1
listener="{listener}"
[gateway.mock]
endpoint="http://{mock}/v1/chat/completions"
credential_env="WB_M3_CRASH_MOCK"
[gateway.models]
demo="demo"
[gateway.keys.local]
sha256="{digest}"
aliases=["demo"]
[ledger]
path="test.sqlite3"
instance_limit_micro={instance}
key_limit_micro={key}
busy_ms=75
acquire_ms=2000
operation_ms=3000
[ledger.pricing.legacy.demo]
revision="test-rates"
input_per_million=1000000
output_per_million=1000000
input_tokens_per_byte=1
input_overhead_tokens=0
"#
    )
}

fn write_config(directory: &TempDir, instance: i64, key: i64) -> std::path::PathBuf {
    let path = directory.path().join("gateway.toml");
    std::fs::write(
        &path,
        fixture_text(
            "127.0.0.1:8080".parse().unwrap(),
            "127.0.0.1:18081".parse().unwrap(),
            instance,
            key,
        ),
    )
    .unwrap();
    path
}

async fn fixture(instance: i64, key: i64) -> (TempDir, config::GatewayConfig, Ledger) {
    let directory = private_directory();
    let cfg = config::read(&write_config(&directory, instance, key)).unwrap();
    let ledger = Ledger::open(cfg.ledger.unwrap()).await.unwrap();
    let gateway = cfg.gateway.unwrap();
    assert_eq!(ledger.import_keys(&gateway).await.unwrap(), 1);
    (directory, gateway, ledger)
}

async fn reserve(
    ledger: &Ledger,
    ordinal: usize,
    exposure: i64,
    now: i64,
) -> Result<String, Error> {
    reserve_key(ledger, "local", ordinal, exposure, now).await
}

async fn reserve_key(
    ledger: &Ledger,
    key: &str,
    ordinal: usize,
    exposure: i64,
    now: i64,
) -> Result<String, Error> {
    let rate = ledger.config.card("legacy", "demo").unwrap();
    ledger
        .reserve(
            Reservation {
                request_id: REQUEST,
                guard: None,
                ordinal,
                key,
                target: "legacy",
                provider: "openai",
                model: "demo",
                rates: &rate,
                input_estimate: exposure,
                output_allowance: 10,
                exposure,
            },
            now,
        )
        .await
}

fn reported(input: u64, output: u64) -> UsageEvidence {
    ProviderKind::OpenAi.extract_usage(
        serde_json::json!({"usage":{
            "prompt_tokens":input,"completion_tokens":output,"total_tokens":input+output
        }})
        .to_string()
        .as_bytes(),
    )
}

async fn state(ledger: &Ledger, id: &str) -> (String, Option<i64>) {
    sqlx::query_as("SELECT state,charge_micro FROM attempts WHERE id=?")
        .bind(id)
        .fetch_one(&ledger.pool)
        .await
        .unwrap()
}

async fn count(ledger: &Ledger) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM attempts")
        .fetch_one(&ledger.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn migrations_and_effective_pragmas_on_independent_connections() {
    let (_directory, _, ledger) = fixture(30, 30).await;
    let mut first = ledger.pool.acquire().await.unwrap();
    let mut second = ledger.pool.acquire().await.unwrap();
    for connection in [&mut first, &mut second] {
        let wal: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(&mut **connection)
            .await
            .unwrap();
        let full: i64 = sqlx::query_scalar("PRAGMA synchronous")
            .fetch_one(&mut **connection)
            .await
            .unwrap();
        let fk: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&mut **connection)
            .await
            .unwrap();
        let busy: i64 = sqlx::query_scalar("PRAGMA busy_timeout")
            .fetch_one(&mut **connection)
            .await
            .unwrap();
        let version: String = sqlx::query_scalar("SELECT sqlite_version()")
            .fetch_one(&mut **connection)
            .await
            .unwrap();
        assert_eq!((wal.as_str(), full, fk, busy), ("wal", 2, 1, 75));
        println!(
            "SQLite {version} journal={wal} synchronous={full} foreign_keys={fk} busy_timeout_ms={busy}"
        );
    }
    drop((first, second));
    let versions: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&ledger.pool)
            .await
            .unwrap();
    assert_eq!(versions, [1, 2, 3, 4]);
    ledger.close().await;
}

async fn secondary(ledger: &Ledger) -> Ledger {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(
            SqliteConnectOptions::new()
                .filename(&ledger.config.path)
                .foreign_keys(true)
                .synchronous(SqliteSynchronous::Full)
                .busy_timeout(Duration::from_millis(75)),
        )
        .await
        .unwrap();
    Ledger {
        pool,
        write_turn: Default::default(),
        _ownership: ledger._ownership.try_clone().unwrap(),
        config: ledger.config.clone(),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn independent_connections_race_both_budget_scopes_atomically() {
    for (instance, key) in [(6, 20), (20, 6)] {
        let (_directory, _, ledger) = fixture(instance, key).await;
        let other = Arc::new(secondary(&ledger).await);
        let ledger = Arc::new(ledger);
        let barrier = Arc::new(Barrier::new(2));
        let mut handles = Vec::new();
        for (i, connection) in [ledger.clone(), other.clone()].into_iter().enumerate() {
            let barrier = barrier.clone();
            handles.push(tokio::spawn(async move {
                barrier.wait().await;
                reserve(&connection, i + 1, 5, DAY + 2).await
            }));
        }
        let mut admitted = 0;
        for handle in handles {
            match handle.await.unwrap() {
                Ok(_) => admitted += 1,
                Err(Error::BudgetExceeded) => {}
                Err(error) => panic!("{error}"),
            }
        }
        assert_eq!(admitted, 1);
        assert_eq!(count(&ledger).await, 1);
        assert_eq!(
            ledger
                .summary(None, DAY + 2)
                .await
                .unwrap()
                .exposure
                .reserved_micro,
            5
        );
        assert_eq!(
            ledger
                .summary(Some("local"), DAY + 2)
                .await
                .unwrap()
                .exposure
                .reserved_micro,
            5
        );
        assert_eq!(
            ledger.summary(None, DAY + 2).await.unwrap().remaining_micro,
            instance - 5
        );
    }
}

#[tokio::test]
async fn settles_above_estimate_idempotently_and_preserves_conflicts() {
    let (_directory, _, ledger) = fixture(8, 8).await;
    let id = reserve(&ledger, 1, 2, DAY - 1).await.unwrap();
    assert_ne!(id, attempt_id(REQUEST, 2));
    assert_eq!(
        ledger
            .summary(Some("local"), DAY - 1)
            .await
            .unwrap()
            .day_utc,
        0
    );
    ledger.dispatch(&id, DAY - 1).await.unwrap();
    for _ in 0..2 {
        ledger
            .finalize(&id, reported(7, 5), true, DAY + 1)
            .await
            .unwrap();
    }
    assert!(matches!(
        ledger.finalize(&id, reported(7, 6), true, DAY + 1).await,
        Err(Error::Conflict)
    ));
    assert_eq!(state(&ledger, &id).await, ("settled".into(), Some(12)));
    let old = ledger.summary(Some("local"), DAY - 1).await.unwrap();
    assert!(old.exhausted);
    assert_eq!(old.exposure.settled_micro, 12);
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ledger_journal WHERE attempt_id=? AND event='settle'",
    )
    .bind(&id)
    .fetch_one(&ledger.pool)
    .await
    .unwrap();
    assert_eq!(events, 1);
    assert_eq!(
        ledger
            .summary(Some("local"), DAY + 1)
            .await
            .unwrap()
            .exposure
            .settled_micro,
        0
    );
}

#[tokio::test]
async fn rollover_rollback_and_rate_changes_preserve_old_liability() {
    let (_directory, _, ledger) = fixture(9, 9).await;
    let prior = reserve(&ledger, 1, 8, DAY - 1).await.unwrap();
    ledger.dispatch(&prior, DAY - 1).await.unwrap();
    assert!(matches!(
        reserve(&ledger, 2, 2, 4 * DAY).await,
        Err(Error::BudgetExceeded)
    ));
    let newest = reserve(&ledger, 2, 1, 2 * DAY).await.unwrap();
    ledger.release_unused(&newest, 2 * DAY).await.unwrap();
    let rolled = ledger.summary(None, 0).await.unwrap();
    assert_eq!((rolled.day_utc, rolled.exposure.unresolved_micro), (2, 8));
    ledger
        .finalize(&prior, reported(2, 4), true, 2 * DAY)
        .await
        .unwrap();
    let stored_day: i64 = sqlx::query_scalar("SELECT day FROM attempts WHERE id=?")
        .bind(&prior)
        .fetch_one(&ledger.pool)
        .await
        .unwrap();
    assert_eq!(stored_day, 0);
    assert_eq!(
        ledger
            .summary(None, 2 * DAY)
            .await
            .unwrap()
            .exposure
            .settled_micro,
        0
    );
    let post = reserve(&ledger, 3, 2, 2 * DAY).await.unwrap();
    ledger.dispatch(&post, 2 * DAY).await.unwrap();
    let config = ledger.config.clone();
    ledger.close().await;
    let file = _directory.path().join("gateway.toml");
    let text = std::fs::read_to_string(&file)
        .unwrap()
        .replace("1000000", "2000000");
    std::fs::write(&file, text).unwrap();
    let changed = config::read(&file).unwrap().ledger.unwrap();
    assert_eq!(changed.path.canonicalize().unwrap(), config.path);
    let recovered = Ledger::open(changed).await.unwrap();
    // Recovery prevents a terminal update from overriding uncertainty; the
    // old snapshot can still price evidence without reading the new rates.
    assert!(matches!(
        recovered
            .finalize(&post, reported(2, 4), true, 2 * DAY)
            .await,
        Err(Error::Conflict)
    ));
    let rates: String = sqlx::query_scalar("SELECT rates FROM attempts WHERE id=?")
        .bind(&post)
        .fetch_one(&recovered.pool)
        .await
        .unwrap();
    let rates: RateCard = serde_json::from_str(&rates).unwrap();
    assert_eq!(rates.charge(reported(2, 4)), Some(6));
    assert_eq!(
        recovered
            .config
            .card("legacy", "demo")
            .unwrap()
            .charge(reported(2, 4)),
        Some(12)
    );
}

#[tokio::test]
async fn missed_usage_recovery_and_reconciliation_keep_the_original_evidence() {
    let (_directory, _, ledger) = fixture(8, 8).await;
    let id = reserve(&ledger, 1, 6, DAY).await.unwrap();
    ledger.dispatch(&id, DAY).await.unwrap();
    let partial = ProviderKind::OpenAi.extract_usage(br#"{"usage":{"prompt_tokens":3}}"#);
    ledger.observe(&id, partial).await.unwrap();
    ledger
        .finalize(&id, UsageEvidence::Unknown, false, DAY)
        .await
        .unwrap();
    assert!(matches!(
        reserve(&ledger, 2, 3, DAY).await,
        Err(Error::BudgetExceeded)
    ));
    let evidence: String = sqlx::query_scalar("SELECT evidence FROM attempts WHERE id=?")
        .bind(&id)
        .fetch_one(&ledger.pool)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_str::<UsageEvidence>(&evidence).unwrap(),
        partial
    );
    for _ in 0..2 {
        ledger
            .reconcile(&id, 4, "invoice-reviewed", DAY)
            .await
            .unwrap();
    }
    assert!(matches!(
        ledger.reconcile(&id, 5, "invoice-reviewed", DAY).await,
        Err(Error::Conflict)
    ));
    assert!(matches!(
        ledger.reconcile(&id, 4, "untrusted text", DAY).await,
        Err(Error::Invalid)
    ));
    assert_eq!(state(&ledger, &id).await, ("reconciled".into(), Some(4)));
    let retained: String = sqlx::query_scalar("SELECT evidence FROM attempts WHERE id=?")
        .bind(&id)
        .fetch_one(&ledger.pool)
        .await
        .unwrap();
    assert_eq!(evidence, retained);
    assert_eq!(ledger.summary(None, DAY).await.unwrap().remaining_micro, 4);
}

#[tokio::test]
async fn database_busy_and_failed_dispatch_journal_leave_no_partial_changes() {
    let (_directory, _, ledger) = fixture(50, 50).await;
    let other = secondary(&ledger).await;
    let blocker = ledger.writer().await.unwrap();
    assert!(matches!(
        reserve(&other, 1, 2, DAY).await,
        Err(Error::Database)
    ));
    blocker.rollback().await.unwrap();
    assert_eq!(count(&ledger).await, 0);
    let id = reserve(&ledger, 1, 2, DAY).await.unwrap();
    sqlx::query("CREATE TRIGGER reject_dispatch BEFORE INSERT ON ledger_journal WHEN NEW.event='dispatch' BEGIN SELECT RAISE(ABORT,'fixture'); END")
        .execute(&ledger.pool).await.unwrap();
    assert!(matches!(
        ledger.dispatch(&id, DAY).await,
        Err(Error::Database)
    ));
    assert_eq!(state(&ledger, &id).await, ("reserved".into(), None));
    ledger.recover().await.unwrap();
    ledger.recover().await.unwrap();
    assert_eq!(state(&ledger, &id).await, ("released".into(), None));
}

#[tokio::test]
async fn ownership_and_revocation_survive_reopen_and_reimport() {
    let (_directory, gateway, ledger) = fixture(10, 10).await;
    let id = reserve(&ledger, 1, 1, DAY).await.unwrap();
    ledger.dispatch(&id, DAY).await.unwrap();
    ledger
        .finalize(&id, reported(3, 2), true, DAY)
        .await
        .unwrap();
    assert!(matches!(
        Ledger::open(ledger.config.clone()).await,
        Err(Error::Owned)
    ));
    assert!(matches!(
        Ledger::open_read(ledger.config.clone()).await,
        Err(Error::Owned)
    ));
    ledger.revoke("local").await.unwrap();
    let settings = ledger.config.clone();
    ledger.close().await;
    let reader = Ledger::open_read(settings.clone()).await.unwrap();
    assert!(
        sqlx::query("UPDATE ledger_clock SET newest_day=999")
            .execute(&reader.pool)
            .await
            .is_err()
    );
    reader.close().await;
    let ledger = Ledger::open(settings).await.unwrap();
    assert_eq!(ledger.import_keys(&gateway).await.unwrap(), 0);
    assert!(ledger.active_keys(&gateway).await.unwrap().is_empty());
    assert_eq!(
        ledger
            .summary(Some("local"), DAY)
            .await
            .unwrap()
            .exposure
            .settled_micro,
        5
    );
    assert!(matches!(
        reserve(&ledger, 2, 1, DAY).await,
        Err(Error::Invalid)
    ));
}

pub(crate) fn crash_barrier(stage: &str) {
    use std::io::Write as _;
    if std::env::var("WB_TEST_LEDGER_CRASH_STAGE").as_deref() == Ok(stage) {
        let mut stdout = std::io::stdout().lock();
        writeln!(stdout, "ledger barrier {stage}").unwrap();
        stdout.flush().unwrap();
        drop(stdout);
        // The parent test terminates the subprocess with SIGKILL.
        loop {
            std::thread::park();
        }
    }
}

#[test]
fn crash_gateway_child() {
    let Some(path) = std::env::var_os("WB_TEST_LEDGER_CRASH_CONFIG") else {
        return;
    };
    let cfg = config::read(Path::new(&path)).unwrap();
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(crate::server::serve(cfg))
        .unwrap();
}

async fn ready(reader: &mut BufReader<tokio::process::ChildStdout>, prefix: &str) {
    timeout(Duration::from_secs(5), async {
        loop {
            let mut line = String::new();
            assert_ne!(
                reader.read_line(&mut line).await.unwrap(),
                0,
                "child stopped before {prefix}"
            );
            if line.starts_with(prefix) {
                break;
            }
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn gateway_process_crashes_between_reservation_marker_and_network_send() {
    for stage in ["reserved", "marked"] {
        let directory = private_directory();
        let mock = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let path = directory.path().join("crash.toml");
        std::fs::write(
            &path,
            fixture_text(address, mock.local_addr().unwrap(), 10000, 10000),
        )
        .unwrap();
        let cfg = config::read(&path).unwrap();
        let settings = cfg.ledger.unwrap();
        let ledger = Ledger::open(settings.clone()).await.unwrap();
        ledger.import_keys(&cfg.gateway.unwrap()).await.unwrap();
        ledger.close().await;
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "ledger::tests::crash_gateway_child",
                "--nocapture",
            ])
            .env("WB_TEST_LEDGER_CRASH_CONFIG", &path)
            .env("WB_TEST_LEDGER_CRASH_STAGE", stage)
            .env("WB_M3_CRASH_MOCK", MOCK_TOKEN)
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        ready(&mut stdout, "Listening on ").await;
        let request=tokio::spawn(reqwest::Client::builder().no_proxy().build().unwrap()
            .post(format!("http://{address}/v1/chat/completions")).bearer_auth(GATEWAY_TOKEN)
            .header("content-type","application/json").header("idempotency-key","crash")
            .body(r#"{"model":"demo","messages":[{"role":"user","content":"CRASH_PROMPT_SENTINEL"}]}"#).send());
        ready(&mut stdout, &format!("ledger barrier {stage}")).await;
        assert!(matches!(
            Ledger::open(settings.clone()).await,
            Err(Error::Owned)
        ));
        assert!(
            timeout(Duration::from_millis(25), mock.accept())
                .await
                .is_err()
        );
        child.kill().await.unwrap();
        assert!(!child.wait().await.unwrap().success());
        assert!(request.await.unwrap().is_err());
        let ledger = Ledger::open(settings.clone()).await.unwrap();
        let rows = ledger.unresolved("", 5).await.unwrap();
        assert_eq!(count(&ledger).await, 1);
        let expected = if stage == "reserved" {
            "released"
        } else {
            "uncertain"
        };
        let persisted: String = sqlx::query_scalar("SELECT state FROM attempts")
            .fetch_one(&ledger.pool)
            .await
            .unwrap();
        assert_eq!(persisted, expected);
        let guards: i64 =
            sqlx::query_scalar("SELECT count(*) FROM dispatch_guards WHERE closed_at IS NULL")
                .fetch_one(&ledger.pool)
                .await
                .unwrap();
        assert_eq!(guards, i64::from(stage == "marked"));
        assert_eq!(rows.len(), usize::from(stage == "marked"));
        assert!(
            timeout(Duration::from_millis(25), mock.accept())
                .await
                .is_err()
        );
        ledger.close().await;
        let ledger = Ledger::open(settings).await.unwrap();
        assert_eq!(count(&ledger).await, 1);
    }
}

#[tokio::test]
async fn m4_migration_preserves_a_live_m3_database() {
    use sqlx::Connection;
    let directory = private_directory();
    let cfg = config::read(&write_config(&directory, 1000, 1000)).unwrap();
    let settings = cfg.ledger.unwrap();
    let gateway = cfg.gateway.unwrap();
    let (db, ownership) = open_storage(&settings.path, true).unwrap();
    let options = SqliteConnectOptions::new()
        .filename(db)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Full)
        .foreign_keys(true)
        .busy_timeout(Duration::from_millis(75));
    let mut connection = options.connect().await.unwrap();
    MIGRATIONS.run_to(1, &mut connection).await.unwrap();
    let before: Option<String> =
        sqlx::query_scalar("SELECT name FROM sqlite_schema WHERE name='operational_records'")
            .fetch_optional(&mut connection)
            .await
            .unwrap();
    assert!(before.is_none());
    connection.close().await.unwrap();
    let ledger = Ledger {
        pool: SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .unwrap(),
        config: settings.clone(),
        write_turn: Default::default(),
        _ownership: ownership,
    };
    ledger.import_keys(&gateway).await.unwrap();
    let id = reserve(&ledger, 1, 20, DAY).await.unwrap();
    ledger.dispatch(&id, DAY).await.unwrap();
    ledger
        .finalize(&id, reported(4, 2), true, DAY)
        .await
        .unwrap();
    ledger.close().await;
    let upgraded = Ledger::open(settings).await.unwrap();
    assert_eq!(state(&upgraded, &id).await, ("settled".into(), Some(6)));
    let versions: Vec<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&upgraded.pool)
            .await
            .unwrap();
    assert_eq!(versions, [1, 2, 3, 4]);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM ledger_journal")
            .fetch_one(&upgraded.pool)
            .await
            .unwrap(),
        3
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM operational_records")
            .fetch_one(&upgraded.pool)
            .await
            .unwrap(),
        0
    );
}

const POOLS: &str = r#"
[ledger.tenants.support]
keys=["local", "backup"]
limit_micro=6
[ledger.tenants.search]
keys=["other"]
limit_micro=40
"#;

fn settings_with(directory: &TempDir, pools: &str) -> Result<LedgerConfig, config::ConfigError> {
    let path = write_config(directory, 100, 100);
    let base = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, base + pools).unwrap();
    Ok(config::read(&path)?.ledger.unwrap())
}

#[test]
fn tenant_policies_reject_ambiguous_invalid_and_negative_bindings() {
    let directory = private_directory();
    for bad in [
        POOLS.replace("limit_micro=6", "limit_micro=6\nconcurrency=0"),
        POOLS.replace("limit_micro=6", "limit_micro=6\nconcurrency=17"),
        POOLS.replace("backup", "local"),
        POOLS.replace("other", "local"),
        POOLS.replace("other", "other key"),
        POOLS.replace("search", "'bad id'"),
        POOLS.replace("limit_micro=6", "limit_micro=-1"),
        POOLS.replace("[\"other\"]", "[]"),
    ] {
        assert!(matches!(
            settings_with(&directory, &bad),
            Err(config::ConfigError::InvalidLedger)
        ));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_keys_share_one_atomic_pool_without_affecting_another_tenant() {
    let (directory, gateway, original) = fixture(100, 100).await;
    original.close().await;
    let settings = settings_with(&directory, POOLS).unwrap();
    let ledger = Arc::new(Ledger::open(settings).await.unwrap());
    for key in ["backup", "other"] {
        ledger
            .create_key(key, vec!["demo".into()], &gateway)
            .await
            .unwrap();
    }
    let other = Arc::new(secondary(&ledger).await);
    let barrier = Arc::new(Barrier::new(2));
    let mut handles = Vec::new();
    for (connection, key, ordinal) in [(ledger.clone(), "local", 1), (other, "backup", 2)] {
        let barrier = barrier.clone();
        handles.push(tokio::spawn(async move {
            barrier.wait().await;
            reserve_key(&connection, key, ordinal, 5, DAY).await
        }));
    }
    let mut accepted = 0;
    for handle in handles {
        match handle.await.unwrap() {
            Ok(_) => accepted += 1,
            Err(Error::BudgetExceeded) => {}
            Err(error) => panic!("{error}"),
        }
    }
    assert_eq!(accepted, 1);
    assert_eq!(count(&ledger).await, 1);
    let pool = ledger.tenant_summary("support", DAY).await.unwrap();
    assert_eq!(pool.exposure.reserved_micro, 5);
    assert_eq!(pool.remaining_micro, 1);
    reserve_key(&ledger, "other", 3, 40, DAY).await.unwrap();
    assert_eq!(
        ledger
            .tenant_summary("search", DAY)
            .await
            .unwrap()
            .remaining_micro,
        0
    );
    reserve(&ledger, 4, 1, DAY).await.unwrap();
    assert_eq!(ledger.summary(None, DAY).await.unwrap().remaining_micro, 54);
}

#[tokio::test]
async fn membership_is_atomic_immutable_and_cannot_be_disabled_or_bypassed() {
    let (directory, gateway, original) = fixture(100, 100).await;
    original
        .create_key("other", vec!["demo".into()], &gateway)
        .await
        .unwrap();
    original.close().await;
    let incomplete = settings_with(&directory, &POOLS.replace("other", "unknown")).unwrap();
    assert!(matches!(
        Ledger::open(incomplete).await,
        Err(Error::TenantConflict)
    ));
    // A failed enrollment must not bind a subset of the existing keys.
    let ledger = Ledger::open(settings_with(&directory, "").unwrap())
        .await
        .unwrap();
    ledger.close().await;
    let ledger = Ledger::open(settings_with(&directory, POOLS).unwrap())
        .await
        .unwrap();
    assert!(matches!(
        ledger
            .create_key("unmapped", vec!["demo".into()], &gateway)
            .await,
        Err(Error::TenantConflict)
    ));
    assert_eq!(ledger.list_keys("", 10).await.unwrap().len(), 2);
    assert!(
        sqlx::query("UPDATE tenant_keys SET tenant_id='search' WHERE key_id='local'")
            .execute(&ledger.pool)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("DELETE FROM tenant_keys WHERE key_id='local'")
            .execute(&ledger.pool)
            .await
            .is_err()
    );
    ledger.close().await;
    for wrong in [
        String::new(),
        POOLS.replace("local", "missing"),
        POOLS.replace("support", "new"),
    ] {
        let config = settings_with(&directory, &wrong).unwrap();
        assert!(matches!(
            Ledger::open(config).await,
            Err(Error::TenantConflict)
        ));
    }
}

#[tokio::test]
async fn enrollment_and_revocation_preserve_historical_charges_and_recovered_liabilities() {
    let (directory, gateway, original) = fixture(100, 100).await;
    let settled = reserve(&original, 1, 1, DAY).await.unwrap();
    original.dispatch(&settled, DAY).await.unwrap();
    original
        .finalize(&settled, reported(1, 1), true, DAY)
        .await
        .unwrap();
    let pending = reserve(&original, 2, 3, DAY).await.unwrap();
    original.dispatch(&pending, DAY).await.unwrap();
    original.close().await;
    let settings = settings_with(&directory, POOLS).unwrap();
    let reader = Ledger::open_read(settings.clone()).await.unwrap();
    assert!(matches!(
        reader.tenant_summary("support", DAY).await,
        Err(Error::TenantConflict)
    ));
    reader.close().await;
    let ledger = Ledger::open(settings).await.unwrap();
    ledger
        .create_key("backup", vec!["demo".into()], &gateway)
        .await
        .unwrap();
    ledger.revoke("local").await.unwrap();
    ledger.close().await;
    let config = settings_with(&directory, &POOLS.replace("\"local\", ", "")).unwrap();
    let ledger = Ledger::open(config).await.unwrap();
    let pool = ledger.tenant_summary("support", 0).await.unwrap();
    assert_eq!(
        (
            pool.day_utc,
            pool.exposure.settled_micro,
            pool.exposure.unresolved_micro
        ),
        (1, 2, 3)
    );
    assert!(matches!(
        reserve_key(&ledger, "backup", 3, 2, DAY).await,
        Err(Error::BudgetExceeded)
    ));
    assert!(matches!(
        reserve_key(&ledger, "backup", 3, 4, 2 * DAY).await,
        Err(Error::BudgetExceeded)
    ));
    ledger
        .reconcile(&pending, 4, "invoice-reviewed", 2 * DAY)
        .await
        .unwrap();
    assert_eq!(
        ledger
            .tenant_summary("support", DAY)
            .await
            .unwrap()
            .remaining_micro,
        0
    );
    reserve_key(&ledger, "backup", 3, 6, 2 * DAY).await.unwrap();
    ledger.close().await;
    let wrong = settings_with(
        &directory,
        &POOLS
            .replace("\"local\", ", "")
            .replace("\"other\"", "\"local\", \"other\""),
    )
    .unwrap();
    assert!(matches!(
        Ledger::open(wrong).await,
        Err(Error::TenantConflict)
    ));
}

#[tokio::test]
async fn usage_pages_export_only_accounting_evidence_and_admission_prices() {
    let (directory, _, original) = fixture(100, 100).await;
    let ungrouped = reserve(&original, 1, 4, DAY).await.unwrap();
    original.release_unused(&ungrouped, DAY).await.unwrap();
    original.close().await;
    let ledger = Ledger::open(settings_with(&directory, POOLS).unwrap())
        .await
        .unwrap();
    let settled = reserve(&ledger, 2, 1, DAY).await.unwrap();
    ledger.dispatch(&settled, DAY).await.unwrap();
    ledger
        .finalize(&settled, reported(2, 1), true, DAY)
        .await
        .unwrap();
    let pending = reserve(&ledger, 3, 2, DAY).await.unwrap();
    ledger.dispatch(&pending, DAY).await.unwrap();
    ledger
        .finalize(&pending, UsageEvidence::Unknown, false, DAY)
        .await
        .unwrap();
    ledger
        .reconcile(&pending, 1, "provider-confirmed", DAY)
        .await
        .unwrap();
    ledger.close().await;
    let config = settings_with(
        &directory,
        &POOLS.replace("limit_micro=6", "limit_micro=10"),
    )
    .unwrap();
    let reader = Ledger::open_read(config).await.unwrap();
    assert_eq!(
        reader
            .tenant_summary("support", DAY)
            .await
            .unwrap()
            .remaining_micro,
        6
    );
    let first = serde_json::to_value(reader.usage("", 2).await.unwrap()).unwrap();
    assert_eq!(first[0]["id"], ungrouped);
    assert_eq!(first[0]["tenant_id"], "support");
    assert!(first[0]["tenant_limit_micro"].is_null());
    assert_eq!(first[1]["id"], settled);
    assert_eq!(first[1]["tenant_limit_micro"], 6);
    assert_eq!(first[1]["charge_micro"], 3);
    assert_eq!(first[1]["rates"]["input_per_million"], 1_000_000);
    assert_eq!(first[1]["evidence"]["counters"]["prompt_tokens"], 2);
    let second = serde_json::to_value(reader.usage(&settled, 2).await.unwrap()).unwrap();
    assert_eq!(second.as_array().unwrap().len(), 1);
    assert_eq!(second[0]["id"], pending);
    assert_eq!(second[0]["reconciliation_reason"], "provider-confirmed");
    assert_eq!(second[0]["evidence_kind"], "unknown");
    assert_eq!(second[0]["charge_micro"], 1);
    assert!(reader.usage(&pending, 200).await.unwrap().is_empty());
    for page in [("", 0), ("", 201), ("a".repeat(101).as_str(), 1)] {
        assert!(matches!(
            reader.usage(page.0, page.1).await,
            Err(Error::Invalid)
        ));
    }
    for forbidden in [
        "digest",
        "aliases",
        GATEWAY_TOKEN,
        MOCK_TOKEN,
        "credential_env",
    ] {
        assert!(!first.to_string().contains(forbidden));
        assert!(!second.to_string().contains(forbidden));
    }
}

#[tokio::test]
async fn drained_ledger_releases_ownership_even_with_an_inherited_descriptor() {
    let (_directory, _, ledger) = fixture(10, 10).await;
    let settings = ledger.config.clone();
    // A parallel process launch can briefly retain a descriptor until exec.
    let inherited = ledger._ownership.try_clone().unwrap();
    ledger.close().await;
    let next = Ledger::open(settings.clone()).await.unwrap();
    drop(inherited);
    assert!(matches!(
        Ledger::open_read(settings).await,
        Err(Error::Owned)
    ));
    next.close().await;
}

async fn guarded(
    ledger: &Ledger,
    request_id: &str,
    ordinal: usize,
    now: i64,
) -> Result<String, Error> {
    let card = ledger.config.card("legacy", "demo").unwrap();
    ledger
        .reserve(
            Reservation {
                request_id,
                ordinal,
                guard: Some(&[7; 32]),
                key: "local",
                target: "legacy",
                provider: "openai",
                model: "demo",
                rates: &card,
                input_estimate: 1,
                output_allowance: 1,
                exposure: 10,
            },
            now,
        )
        .await
}

#[tokio::test]
async fn guard_expiry_requires_every_attempt_to_close() {
    let (_dir, _, ledger) = fixture(100, 100).await;
    let first = guarded(&ledger, "original", 1, DAY).await.unwrap();
    ledger.dispatch(&first, DAY).await.unwrap();
    ledger
        .finalize(&first, UsageEvidence::Unknown, false, DAY)
        .await
        .unwrap();
    let next = guarded(&ledger, "original", 2, DAY).await.unwrap();
    ledger.dispatch(&next, DAY).await.unwrap();
    ledger
        .finalize(&next, reported(1, 2), true, DAY)
        .await
        .unwrap();
    assert!(matches!(
        guarded(&ledger, "again", 1, DAY * 10).await,
        Err(Error::Duplicate)
    ));
    assert_eq!(
        ledger
            .summary(None, DAY * 10)
            .await
            .unwrap()
            .exposure
            .unresolved_micro,
        10
    );
    ledger
        .reconcile(&first, 3, "invoice-reviewed", DAY * 10)
        .await
        .unwrap();
    for now in [0, DAY * 11 - 1] {
        assert!(matches!(
            guarded(&ledger, "again", 1, now).await,
            Err(Error::Duplicate)
        ));
    }
    let second = guarded(&ledger, "again", 1, DAY * 11).await.unwrap();
    ledger.release_unused(&second, DAY * 11).await.unwrap();
    let third = guarded(&ledger, "new", 1, DAY * 11).await.unwrap();
    ledger.dispatch(&third, DAY * 11).await.unwrap();
    ledger
        .finalize(&third, reported(1, 1), true, DAY * 11 + 5)
        .await
        .unwrap();
    assert!(matches!(
        guarded(&ledger, "reuse", 1, DAY * 12).await,
        Err(Error::Duplicate)
    ));
    guarded(&ledger, "reuse", 1, DAY * 12 + 5).await.unwrap();
    assert_eq!(
        state(&ledger, &first).await,
        ("reconciled".to_owned(), Some(3))
    );
    assert_eq!(count(&ledger).await, 5);
}

#[tokio::test]
async fn guard_quota_never_evicts_open_work_and_revocation_retains_liability() {
    let (_dir, _, ledger) = fixture(100, 100).await;
    sqlx::query(
        "WITH RECURSIVE ids(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM ids WHERE n<?)
        INSERT INTO dispatch_guards(key_id,digest,request_id)
        SELECT 'local',cast(printf('%032d',n) AS BLOB),printf('row-%d',n) FROM ids",
    )
    .bind(guard::CAPACITY)
    .execute(&ledger.pool)
    .await
    .unwrap();
    assert!(matches!(
        guarded(&ledger, "full", 1, DAY * 100).await,
        Err(Error::GuardCapacity)
    ));
    assert_eq!(count(&ledger).await, 0);
    sqlx::query("UPDATE dispatch_guards SET closed_at=0 WHERE request_id='row-1'")
        .execute(&ledger.pool)
        .await
        .unwrap();
    let id = guarded(&ledger, "now-fits", 1, DAY * 100).await.unwrap();
    ledger.dispatch(&id, DAY * 100).await.unwrap();
    assert!(matches!(
        guarded(&ledger, "duplicate", 1, DAY * 101).await,
        Err(Error::Duplicate)
    ));
    ledger.revoke("local").await.unwrap();
    assert!(matches!(
        guarded(&ledger, "revoked", 1, DAY * 101).await,
        Err(Error::Invalid)
    ));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM dispatch_guards")
            .fetch_one(&ledger.pool)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        ledger
            .summary(None, DAY * 101)
            .await
            .unwrap()
            .exposure
            .unresolved_micro,
        10
    );
}

#[tokio::test]
async fn guard_claim_rolls_back_with_denied_or_failed_reservation() {
    let (_dir, _, ledger) = fixture(10, 10).await;
    let pending = reserve(&ledger, 1, 10, DAY).await.unwrap();
    assert!(matches!(
        guarded(&ledger, "test", 1, DAY).await,
        Err(Error::BudgetExceeded)
    ));
    ledger.release_unused(&pending, DAY).await.unwrap();
    sqlx::query(
        "CREATE TRIGGER fail_journal BEFORE INSERT ON ledger_journal
        BEGIN SELECT RAISE(ABORT,'fixture'); END",
    )
    .execute(&ledger.pool)
    .await
    .unwrap();
    assert!(matches!(
        guarded(&ledger, "test", 1, DAY).await,
        Err(Error::Database)
    ));
    assert_eq!(count(&ledger).await, 1);
    sqlx::query("DROP TRIGGER fail_journal")
        .execute(&ledger.pool)
        .await
        .unwrap();
    guarded(&ledger, "test", 1, DAY).await.unwrap();
}

#[tokio::test]
async fn writer_wait_counts_toward_deadline_and_cannot_dispatch_later() {
    let (_dir, _, ledger) = fixture(50, 50).await;
    let turn = ledger.write_turn.lock().await;
    let result = ledger
        .bounded_write(
            Instant::now() + Duration::from_millis(15),
            guarded(&ledger, "expired", 1, DAY),
        )
        .await;
    assert!(matches!(result, Err(Error::Timeout)));
    drop(turn);
    let id = ledger
        .bounded_write(
            Instant::now() + Duration::from_secs(2),
            guarded(&ledger, "live", 1, DAY),
        )
        .await
        .unwrap();
    assert_eq!(count(&ledger).await, 1);
    assert_eq!(state(&ledger, &id).await.0, "reserved");
}
