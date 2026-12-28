//! W5.5 (D-102, D-198): every row of our Security log gets a copy outside
//! the database within a minute, which the app can neither read nor remove,
//! and the app reads a row of the log only until that copy is kept.

mod support;

use std::collections::BTreeSet;

use app::mail::Alert;
use app::security::{self, Event, Reason};
use app::storage::Storage;
use app::testing::fixtures;
use laravel::db;
use laravel::mail;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::storage::{ENDPOINT, storage_running};

const BUCKET: &str = "recordant-security";

fn with(bucket: &'static str) -> Application {
    app::testing::configure()
        .with_envs([
            ("STORAGE_ENDPOINT", ENDPOINT),
            ("SECURITY_BUCKET", bucket),
            ("SECURITY_ACCESS_KEY_ID", "dev-web-security"),
            ("SECURITY_SECRET_ACCESS_KEY", "dev-web-security"),
            ("ALERTS_TO", "ops@recordant.test"),
        ])
        .create()
}

/// The web server, whose scheduler does this.
fn web() -> Application {
    with(BUCKET)
}

/// The same, while the storage refuses.
fn refused() -> Application {
    with("recordant-ledger")
}

/// Every copy whose name has `id` in it, line by line, as only someone with
/// another key can read them.
async fn copies(id: &str) -> laravel::Result<Vec<Value>> {
    let mut storage = laravel::config().section::<Storage>().clone();
    storage.security_key = Some("dev-tests-digests".to_owned());
    storage.security_secret = Some("dev-tests-digests".to_owned());
    let client = storage.security()?;
    let page = client.list_objects_v2().bucket(BUCKET).send().await?;
    let mut lines = Vec::new();
    for name in page.contents().iter().filter_map(|file| file.key()) {
        if name.contains(id) {
            let file = client.get_object().bucket(BUCKET).key(name).send().await?;
            let bytes = file.body.collect().await?.into_bytes();
            for line in std::str::from_utf8(&bytes)?.lines() {
                lines.push(serde_json::from_str(line)?);
            }
        }
    }
    Ok(lines)
}

async fn ids() -> laravel::Result<Vec<String>> {
    db::query!("SELECT id FROM security_log ORDER BY id")
        .select()
        .await?
        .iter()
        .map(|row| row.try_get("id"))
        .collect()
}

async fn due() -> laravel::Result<i64> {
    let due: Option<i64> = db::query!("SELECT count(*) FROM security_copies_due")
        .scalar()
        .await?;
    Ok(due.unwrap_or_default())
}

/// The first criterion: the scheduler's next run, a minute later, copies
/// every row as it is, once.
#[laravel::test(app = web)]
async fn every_row_is_copied_within_a_minute(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let company = fixtures::company("Luzon Freight", "luzon").await?;
    let rosa = fixtures::user("Rosa Lim", "rosa@luzon.test").await?;
    security::record(Event::ActivityChainBroken {
        company,
        reason: Reason::TwelveHours,
    })
    .await?;
    let id = str::ulid();
    db::query!(
        "INSERT INTO security_log (id, event, actor_id, subject_user_id, ip, device)
         VALUES ({id}, 'test.everything', {rosa.id}, {rosa.id}, '203.0.113.7', 'Firefox on \"Windows\"')"
    )
    .insert()
    .await?;
    assert_eq!(due().await?, 2);

    app.command("security:copy")
        .await
        .assert_successful()
        .assert_output_contains("Rows of the Security log copied: 2.");
    let (ids, copied) = (ids().await?, copies(&id.to_string()).await?);
    assert_eq!(copied.len(), 2);
    let named: BTreeSet<_> = copied.iter().filter_map(|row| row["id"].as_str()).collect();
    assert_eq!(named, ids.iter().map(String::as_str).collect());
    let whole = copied
        .iter()
        .find(|row| row["id"] == json!(id))
        .expect("its copy");
    let mut without_time = whole.clone();
    let time = without_time["occurred_at"].take();
    assert!(
        time.as_str().is_some_and(|time| time.starts_with("20")),
        "{time}"
    );
    assert_eq!(
        without_time,
        json!({
            "id": id,
            "occurred_at": null,
            "event": "test.everything",
            "reason": null,
            "actor_id": rosa.id,
            "subject_user_id": rosa.id,
            "company_id": null,
            "other_company_id": null,
            "ip": "203.0.113.7",
            "device": "Firefox on \"Windows\"",
        })
    );
    // Ids only: no name and no address of a person.
    let all = serde_json::to_string(&copied)?;
    assert!(!all.contains("Rosa") && !all.contains("luzon"), "{all}");

    app.command("security:copy")
        .await
        .assert_output_contains("Rows of the Security log copied: 0.");
    app.command("schedule:list")
        .await
        .assert_output_contains("security:copy");
    Ok(())
}

/// Every column of the log is in its copy.
#[laravel::test]
async fn the_copy_has_every_column(_app: Application) -> laravel::Result<()> {
    db::query!("INSERT INTO security_log (id, event) VALUES (new_ulid(), 'test.row')")
        .insert()
        .await?;
    let missing: Option<i64> = db::query!(
        "SELECT count(*) FROM information_schema.columns c, security_rows_to_copy() r
         WHERE c.table_name = 'security_log' AND NOT jsonb_exists(r.content::jsonb, c.column_name)"
    )
    .scalar()
    .await?;
    assert_eq!(missing, Some(0));
    Ok(())
}

/// More rows than fit in one file are all copied by one run.
#[laravel::test(app = web)]
async fn a_long_backlog_goes_in_one_run(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    db::query!(
        "INSERT INTO security_log (id, event)
         SELECT new_ulid(), 'test.many' FROM generate_series(1, 1001)"
    )
    .insert()
    .await?;
    app.command("security:copy")
        .await
        .assert_output_contains("Rows of the Security log copied: 1001.");
    let ids = ids().await?;
    assert_eq!(copies(&ids[0]).await?.len(), 1000);
    assert_eq!(copies(&ids[1000]).await?.len(), 1);
    assert_eq!(due().await?, 0);
    Ok(())
}

/// While the storage refuses, every row waits, and we are told once after
/// fifteen minutes and once when it is over.
#[laravel::test(app = refused)]
async fn what_cannot_be_copied_waits_and_is_told(app: Application) -> laravel::Result<()> {
    if !storage_running() {
        return Ok(());
    }
    let now = laravel::now().timestamp().as_second();
    db::query!(
        "INSERT INTO security_log (id, event, occurred_at)
         VALUES (new_ulid(), 'test.waits', to_timestamp({now}))"
    )
    .insert()
    .await?;
    let mail = mail::fake();
    let run = async |app: &Application| {
        app.command("security:copy")
            .await
            .assert_exit_code(1)
            .assert_error_output_contains("The Security log was not copied: ");
    };
    app.travel(14.minutes());
    run(&app).await;
    mail.assert_queued_times::<Alert>(0);
    app.travel(2.minutes());
    run(&app).await;
    run(&app).await;
    assert_eq!(due().await?, 1);
    mail.assert_queued_times::<Alert>(1);
    mail.assert_queued_where::<Alert>(|email| {
        email.has_to("ops@recordant.test")
            && email.mailable().subject == "The Security log is not being copied"
    });

    let mut storage = laravel::config().section::<Storage>().clone();
    storage.security_bucket = BUCKET.to_owned();
    assert_eq!(security::copy_outside(&storage).await?, 1);
    app.command("security:copy").await.assert_successful();
    mail.assert_queued_times::<Alert>(2);
    mail.assert_queued_where::<Alert>(|email| {
        email.mailable().subject == "The Security log is being copied again"
    });
    Ok(())
}

/// Run `sql` as the app's own login, and say what it met or found.
async fn as_the_app(sql: &'static str) -> String {
    acting_as("SET LOCAL ROLE recordant_app", sql).await
}

/// The same as whoever `role` makes us.
async fn acting_as(role: &'static str, sql: &'static str) -> String {
    let mut found = None;
    let answer = db::transaction(async |tx| {
        tx.query(role).unprepared().await?;
        found = tx.query(sql).scalar::<String>().await?;
        Ok(())
    })
    .await;
    // A test is one transaction, so the role has to be put back.
    let _ = db::query!("RESET ROLE").statement().await;
    answer.map_or_else(
        |error| format!("{error:#}"),
        |()| format!("found {}", found.unwrap_or_default()),
    )
}

/// The app reads a row through the one function, and only until its copy is
/// kept; it can take no row from those that wait but by saying so.
#[laravel::test]
async fn the_app_reads_a_row_only_until_it_is_copied(_app: Application) -> laravel::Result<()> {
    let (first, second): (Ulid, Ulid) = (str::ulid(), str::ulid());
    for id in [first, second] {
        db::query!("INSERT INTO security_log (id, event) VALUES ({id}, 'test.row')")
            .insert()
            .await?;
    }
    let waiting =
        "SELECT coalesce(string_agg(id, ',' ORDER BY id), 'none') FROM security_rows_to_copy()";
    let mut both = [first.to_string(), second.to_string()];
    both.sort();
    assert_eq!(
        as_the_app(waiting).await,
        format!("found {}", both.join(","))
    );
    let first = first.to_string();
    db::query!("SELECT security_rows_copied({first})")
        .statement()
        .await?;
    assert_eq!(as_the_app(waiting).await, format!("found {second}"));
    // Nor does the role of that function see any other row.
    assert_eq!(
        acting_as(
            "SET LOCAL ROLE recordant_copy",
            "SELECT string_agg(id, ',') FROM security_log"
        )
        .await,
        format!("found {second}")
    );
    for sql in [
        "SELECT event FROM security_log",
        "SELECT id FROM security_copies_due",
        "DELETE FROM security_copies_due",
        "INSERT INTO security_copies_due SELECT 'x'",
    ] {
        let met = as_the_app(sql).await;
        assert!(met.contains("permission denied for table"), "{sql}: {met}");
    }
    Ok(())
}
