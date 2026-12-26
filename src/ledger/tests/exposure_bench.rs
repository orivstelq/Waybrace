use super::*;
use sqlx::Row;

// Query from daee9fc. Keep the original nullable scope and bind order for comparison.
const BASELINE: &str = "SELECT
        coalesce(sum(CASE WHEN state IN ('settled','reconciled') THEN charge_micro ELSE 0 END),0) AS settled_micro,
        coalesce(sum(CASE WHEN state='reserved' THEN reserved_micro ELSE 0 END),0) AS reserved_micro,
        coalesce(sum(CASE WHEN state IN ('dispatched','uncertain') THEN reserved_micro ELSE 0 END),0) AS unresolved_micro
        FROM attempts
        WHERE ((state IN ('settled','reconciled') AND day=?) OR state IN ('reserved','dispatched','uncertain'))
          AND (? IS NULL OR key_id=?)";

async fn seed(db: &mut SqliteConnection, history: i64, today: i64, open: i64) {
    sqlx::query(
        "WITH RECURSIVE keys(k) AS (VALUES(0) UNION ALL SELECT k+1 FROM keys WHERE k<63)
         INSERT INTO gateway_keys
         SELECT printf('key%d',k), cast(printf('%032d',k) AS BLOB), '[]',1,1,1,0,NULL FROM keys",
    )
    .execute(&mut *db)
    .await
    .unwrap();
    sqlx::query(
        "WITH RECURSIVE rows(n) AS (
            VALUES(0) UNION ALL SELECT n+1 FROM rows WHERE n+1 < ?1+?2+?3
         ), data AS (
            SELECT n, CASE WHEN n>=?1+?2 THEN
                CASE n%3 WHEN 0 THEN 'reserved' WHEN 1 THEN 'dispatched' ELSE 'uncertain' END
                WHEN n%11=0 THEN 'released' WHEN n%7=0 THEN 'reconciled' ELSE 'settled' END AS s,
                CASE WHEN n>=?1 AND n<?1+?2 THEN 91 ELSE 1+n%90 END AS day
            FROM rows
         )
         INSERT INTO attempts
            (id,request_id,ordinal,key_id,target,provider,model,day,pricing_revision,rates,
             input_estimate,output_allowance,reserved_micro,instance_limit_micro,key_limit_micro,
             state,evidence_kind,charge_micro,reserved_at,dispatched_at,finalized_at)
         SELECT n,n,1,printf('key%d',n%64),'local','openai','demo',day,'mock','{}',
            1,1,100+n%17,100000000,100000000,s,'estimated',
            CASE WHEN s IN ('settled','reconciled') THEN 10+n%29 END,day*86400,
            CASE WHEN s NOT IN ('reserved','released') THEN day*86400+1 END,
            CASE WHEN s NOT IN ('reserved','dispatched') THEN day*86400+2 END
         FROM data",
    )
    .bind(history)
    .bind(today)
    .bind(open)
    .execute(db)
    .await
    .unwrap();
}

async fn baseline(db: &mut SqliteConnection, day: i64, key: Option<&str>) -> Exposure {
    sqlx::query_as(BASELINE)
        .bind(day)
        .bind(key)
        .bind(key)
        .fetch_one(db)
        .await
        .unwrap()
}

fn totals(e: Exposure) -> (i64, i64, i64) {
    (e.settled_micro, e.reserved_micro, e.unresolved_micro)
}

#[tokio::test]
async fn mixed_history_matches_original_exposure_in_both_scopes() {
    let (_dir, _, ledger) = fixture(100, 100).await;
    let mut db = ledger.writer().await.unwrap();
    seed(&mut db, 64, 128, 192).await;
    for day in [1, 91, 92] {
        for key in [
            None,
            Some("local"),
            Some("key2"),
            Some("key6"),
            Some("key7"),
        ] {
            let actual = totals(
                exposure(&mut db, day, key.map_or(Scope::Instance, Scope::Key))
                    .await
                    .unwrap(),
            );
            assert_eq!(
                actual,
                totals(baseline(&mut db, day, key).await),
                "day={day} key={key:?}"
            );
        }
    }
}

#[tokio::test]
async fn exact_reservations_and_overflow_fail_closed() {
    let (_dir, _, ledger) = fixture(100, 100).await;
    let id = reserve(&ledger, 1, 1, 0).await.unwrap();
    reserve(&ledger, 2, 1, DAY).await.unwrap();
    for amount in [1_i64 << 53, i64::MAX] {
        sqlx::query("UPDATE attempts SET reserved_micro=? WHERE id=?")
            .bind(amount)
            .bind(&id)
            .execute(&ledger.pool)
            .await
            .unwrap();
        for key in [None, Some("local")] {
            let summary = ledger.summary(key, DAY).await;
            if amount == i64::MAX {
                assert!(matches!(summary, Err(Error::Database)));
            } else {
                assert_eq!(summary.unwrap().exposure.reserved_micro, amount + 1);
            }
        }
    }
    assert!(matches!(
        reserve(&ledger, 3, 1, DAY).await,
        Err(Error::Database)
    ));
    assert_eq!(count(&ledger).await, 2);
}

#[tokio::test]
#[ignore = "local SQLite exposure benchmark"]
async fn benchmark_exposure() {
    for (history, today, open) in [
        (1_000, 100, 12),
        (100_000, 1_000, 192),
        (500_000, 1_000, 192),
        (100_000, 20_000, 3_840),
    ] {
        let (_dir, _, ledger) = fixture(100, 100).await;
        let mut tx = ledger.writer().await.unwrap();
        seed(&mut tx, history, today, open).await;
        tx.commit().await.unwrap();
        let mut db = ledger.writer().await.unwrap();
        let version: String = sqlx::query_scalar("SELECT sqlite_version()")
            .fetch_one(&mut *db)
            .await
            .unwrap();
        println!("sqlite={version} history={history} today={today} open={open}");
        for key in [None, Some("key7")] {
            let current = if key.is_some() {
                KEY_EXPOSURE
            } else {
                INSTANCE_EXPOSURE
            };
            for sql in [BASELINE, current] {
                // Only the static statements above enter the plan text.
                let query =
                    sqlx::query(sqlx::AssertSqlSafe(format!("EXPLAIN QUERY PLAN {sql}"))).bind(91);
                let query = if sql == BASELINE {
                    query.bind(key).bind(key)
                } else if let Some(key) = key {
                    query.bind(key)
                } else {
                    query
                };
                for row in query.fetch_all(&mut *db).await.unwrap() {
                    println!("{}", row.get::<String, _>("detail"));
                }
            }

            let expected = totals(baseline(&mut db, 91, key).await);
            let mut times = [Vec::new(), Vec::new()];
            for i in 0..110 {
                // Alternate order on the same snapshot and exclude ten warmups per query.
                for variant in [i % 2, 1 - i % 2] {
                    let start = std::time::Instant::now();
                    let e = if variant == 0 {
                        baseline(&mut db, 91, key).await
                    } else {
                        exposure(&mut db, 91, key.map_or(Scope::Instance, Scope::Key))
                            .await
                            .unwrap()
                    };
                    let elapsed = start.elapsed();
                    assert_eq!(totals(e), expected);
                    if i >= 10 {
                        times[variant].push(elapsed);
                    }
                }
            }
            for (name, mut samples) in ["before", "after"].into_iter().zip(times) {
                samples.sort_unstable();
                println!(
                    "{key:?} {expected:?} {name} p50={:?} p95={:?}",
                    samples[49], samples[94]
                );
            }
        }
    }
}
