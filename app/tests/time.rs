//! W1.12: times mean the same instant whatever the database server's time zone.
//!
//! The framework sends every time as `timestamptz`. Written into a column
//! without a time zone, PostgreSQL stores the server's local wall-clock time;
//! read back, the framework takes that wall-clock time as UTC. On a server set
//! to Asia/Manila every such time would come back eight hours late. The tests
//! set the test connection to Manila time to prove our columns are immune.

use app::mfa;
use app::models::User;
use app::testing::fixtures;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

fn app_with_database_sessions() -> Application {
    app::testing::configure()
        .with_envs([("SESSION_DRIVER", "database")])
        .create()
}

/// Make the test's connection behave like a database server in Manila. The
/// test runs in one transaction, so the setting ends with it.
async fn server_in_manila() -> laravel::Result<()> {
    db::query!("SELECT set_config('TimeZone', 'Asia/Manila', true)")
        .statement()
        .await?;
    let zone: Option<String> = db::query!("SELECT current_setting('TimeZone')")
        .scalar()
        .await?;
    assert_eq!(zone.as_deref(), Some("Asia/Manila"));
    Ok(())
}

#[laravel::test]
async fn times_read_back_as_written_on_a_manila_server(_app: Application) -> laravel::Result<()> {
    server_in_manila().await?;

    let created = create!(User {
        name: "Alice",
        email: "alice@acme.test",
        password: "correct horse battery"
    })
    .await?;
    let read = User::find(created.id)
        .await?
        .expect("the user was just created");

    assert_eq!(read.created_at, created.created_at);
    assert_eq!(read.updated_at, created.updated_at);
    let drift = (read.created_at.as_second() - laravel::now().timestamp().as_second()).abs();
    assert!(drift <= 1, "created_at is {drift} seconds away from now");

    Ok(())
}

/// Production keeps sessions in the database; the other tests use memory.
#[laravel::test(app = app_with_database_sessions)]
async fn database_sessions_last_60_idle_minutes_on_a_manila_server(
    app: Application,
) -> laravel::Result<()> {
    server_in_manila().await?;

    let alice = create!(User {
        name: "Alice",
        email: "alice@acme.test",
        password: "correct horse battery"
    })
    .await?;
    let secret = mfa::new_secret();
    let encrypted = mfa::encrypt(&secret)?;
    db::query!(
        "UPDATE users SET mfa_secret = {encrypted}, mfa_confirmed_at = now() WHERE id = {alice.id}"
    )
    .update()
    .await?;
    let company = fixtures::company("Acme", "acme").await?;
    fixtures::member(company, alice.id, "member").await?;

    let password = app
        .post("/login")
        .form([
            ("email", "alice@acme.test"),
            ("password", "correct horse battery"),
        ])
        .await;
    let code = mfa::code_at(&secret, mfa::now())?;
    let signed_in = app
        .post("/login/mfa")
        .with_cookies_from(&password)
        .form([("code", code.as_str())])
        .await;
    signed_in.assert_redirect_to("/inbox");

    // The session is in the database, not in memory.
    app.assert_database_count("sessions", 1).await;

    app.travel(59.minutes());
    let active = app.get("/inbox").with_cookies_from(&signed_in).await;
    active.assert_ok();

    app.travel(61.minutes());
    app.get("/inbox")
        .with_cookies_from(&active)
        .await
        .assert_redirect_to("/login");

    Ok(())
}
