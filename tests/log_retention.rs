//! W5.5 (D-062, D-168): our Security log is kept for 2 years. The nightly
//! command removes what is older and nothing newer, the database decides
//! what is old, and the Activity log is never touched.

mod support;

use app::activity::{self, Event};
use app::testing::fixtures;
use app::{security, tenancy};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use support::security::rows;

/// A row of the Security log as old as `age` says, with its copy outside.
async fn aged(event: &str, age: &str) -> laravel::Result<Ulid> {
    let id = not_copied(event, age).await?;
    db::query!("DELETE FROM security_copies_due WHERE id = {id}")
        .delete()
        .await?;
    Ok(id)
}

async fn not_copied(event: &str, age: &str) -> laravel::Result<Ulid> {
    let id = str::ulid();
    db::query!(
        "INSERT INTO security_log (id, event, occurred_at)
         VALUES ({id}, {event}, now() - {age}::text::interval)"
    )
    .insert()
    .await?;
    Ok(id)
}

async fn events() -> laravel::Result<Vec<String>> {
    Ok(rows().await?.into_iter().map(|row| row.event).collect())
}

#[laravel::test]
async fn only_what_is_past_two_years_goes(app: Application) -> laravel::Result<()> {
    let company = fixtures::company("Luzon Freight", "luzon").await?;
    let rosa = fixtures::user("Rosa", "rosa@luzon.test").await?;
    tenancy::within(company, async |tx| {
        activity::record(
            tx,
            company,
            Some(rosa.id),
            &Event::MemberDeactivated {
                member: rosa.id,
                role: "Staff",
            },
        )
        .await
    })
    .await?;
    db::transaction(async |tx| {
        tx.query(
            "SET LOCAL session_replication_role = replica;
             UPDATE activity_log SET occurred_at = now() - interval '9 years';
             SET LOCAL session_replication_role = origin",
        )
        .unprepared()
        .await
        .map(|_| ())
    })
    .await?;

    for (event, age) in [
        ("test.ten_years", "10 years"),
        ("test.just_past", "2 years 1 minute"),
        ("test.almost", "1 year 11 months 29 days"),
        ("test.today", "0"),
    ] {
        aged(event, age).await?;
    }

    app.command("security:forget-old")
        .await
        .assert_successful()
        .assert_output_contains("Deleted 2 Security log rows older than 2 years.");
    let left = ["security_log.old_rows_deleted", "test.almost", "test.today"];
    assert_eq!(events().await?, left);

    // Nothing more to do, so no row that says something was done.
    app.command("security:forget-old")
        .await
        .assert_successful()
        .assert_output_contains("Nothing in the Security log is older than 2 years.");
    assert_eq!(events().await?, left);

    let entries: Option<i64> = db::query!("SELECT count(*) FROM activity_log")
        .scalar()
        .await?;
    assert_eq!(entries, Some(1), "the Activity log keeps every entry");
    Ok(())
}

/// A row whose copy outside the database is not kept yet stays, however old
/// it is (D-168, D-198).
#[laravel::test]
async fn a_row_without_its_copy_stays(app: Application) -> laravel::Result<()> {
    aged("test.copied", "3 years").await?;
    not_copied("test.not_copied", "3 years").await?;
    app.command("security:forget-old")
        .await
        .assert_output_contains("Deleted 1 Security log row older than 2 years.");
    let left = ["security_log.old_rows_deleted", "test.not_copied"];
    assert_eq!(events().await?, left);
    // The database refuses it too, whoever deletes.
    let error = refusal(
        "recordant_purge",
        "DELETE FROM security_log WHERE occurred_at < now() - interval '2 years'",
    )
    .await;
    assert!(error.contains("security_copies_due"), "{error}");
    Ok(())
}

/// Every night, on one server.
#[laravel::test]
async fn it_runs_every_night(app: Application) {
    app.command("schedule:list")
        .await
        .assert_successful()
        .assert_output_contains("20 18 * * *")
        .assert_output_contains("security:forget-old");
}

/// Run one statement as `role`, and give the error it met.
async fn refusal(role: &'static str, sql: &'static str) -> String {
    let done = db::transaction(async |tx| {
        let role: &'static str = format!("SET LOCAL ROLE {role}").leak();
        tx.query(role).unprepared().await?;
        tx.query(sql).unprepared().await.map(|_| ())
    })
    .await;
    format!("{:#}", done.expect_err("refused"))
}

/// Whoever asks: the app may not delete, and the role that may cannot
/// reach, change or delete a row that is not old.
#[laravel::test]
async fn nobody_can_shorten_the_period(_app: Application) -> laravel::Result<()> {
    aged("test.old", "3 years").await?;
    aged("test.new", "23 months").await?;

    for (role, sql, reason) in [
        (
            "recordant_app",
            "DELETE FROM security_log",
            "permission denied",
        ),
        (
            "recordant_app",
            "INSERT INTO security_log (id, event, occurred_at)
             VALUES ('01JGHXC0000000000000000000', 'test.backdated', now() - interval '3 years')",
            "permission denied",
        ),
        (
            "recordant_purge",
            "UPDATE security_log SET occurred_at = now() - interval '3 years'",
            "permission denied",
        ),
        (
            "recordant_purge",
            "SELECT event FROM security_log",
            "permission denied",
        ),
    ] {
        let error = refusal(role, sql).await;
        assert!(error.contains(reason), "{role}, {sql}: {error}");
    }
    assert_eq!(events().await?, ["test.new", "test.old"]);

    // The trigger holds without the policy, and for the owner of the table.
    db::query!("CREATE POLICY everything ON security_log TO recordant_purge USING (true)")
        .statement()
        .await?;
    db::query!("GRANT UPDATE ON security_log TO recordant_purge")
        .statement()
        .await?;
    for (role, sql) in [
        ("recordant_purge", "DELETE FROM security_log"),
        (
            "recordant_purge",
            "UPDATE security_log SET event = 'test.changed' WHERE occurred_at < now() - interval '2 years'",
        ),
        (
            "recordant",
            "DELETE FROM security_log WHERE occurred_at < now() - interval '2 years'",
        ),
    ] {
        let error = refusal(role, sql).await;
        assert!(error.contains("is write-once"), "{role}, {sql}: {error}");
    }
    db::query!("DROP POLICY everything ON security_log")
        .statement()
        .await?;

    // And the policy without the trigger: all it can reach is old.
    db::query!("ALTER TABLE security_log DISABLE TRIGGER USER")
        .statement()
        .await?;
    db::transaction(async |tx| {
        tx.query("SET LOCAL ROLE recordant_purge; DELETE FROM security_log; RESET ROLE")
            .unprepared()
            .await
            .map(|_| ())
    })
    .await?;
    assert_eq!(events().await?, ["test.new"]);
    Ok(())
}

/// A row added by the app still works, at the database's own time.
#[laravel::test]
async fn the_app_still_adds_rows(_app: Application) -> laravel::Result<()> {
    let company = fixtures::company("Luzon Freight", "luzon").await?;
    let rosa = fixtures::user("Rosa", "rosa@luzon.test").await?.id;
    tenancy::within(company, async |_tx| {
        security::record(security::Event::SignedIn { user: rosa }).await
    })
    .await?;
    let now: Option<bool> =
        db::query!("SELECT occurred_at > now() - interval '1 minute' FROM security_log")
            .scalar()
            .await?;
    assert_eq!(now, Some(true));
    Ok(())
}
