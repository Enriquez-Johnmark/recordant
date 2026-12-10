//! W1.2: the app's database login must be the restricted app role itself.
//! `db:check-login` is run with the production database URL before the app
//! starts; these tests show what it accepts and what it refuses. The managed
//! PostgreSQL check also runs it with a real recordant_app login.

use app::console::database_login::login_problems;
use laravel::db;
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_app_role_is_an_acceptable_login(_app: Application) -> laravel::Result<()> {
    assert_eq!(login_problems("recordant_app").await?, Vec::<String>::new());

    Ok(())
}

#[laravel::test]
async fn a_superuser_login_is_refused(_app: Application) -> laravel::Result<()> {
    let me: String = db::query!("SELECT session_user::text")
        .scalar()
        .await?
        .expect("a login");

    let problems = login_problems(&me).await?;

    assert!(
        problems.contains(&"is not recordant_app".to_owned()),
        "{problems:?}"
    );
    assert!(
        problems.contains(&"is a superuser".to_owned()),
        "{problems:?}"
    );
    assert!(
        problems.iter().any(|p| p.starts_with("owns ")),
        "the test login owns the schema: {problems:?}"
    );

    Ok(())
}

/// The ways an ordinary-looking role could still escape isolation: powers,
/// membership of a stronger role, or owning tables (an owner can switch
/// row-level security off).
#[laravel::test]
async fn every_way_out_is_reported(_app: Application) -> laravel::Result<()> {
    let problems = db::transaction(async |tx| {
        tx.query(
            "DO $$
             BEGIN
                 EXECUTE format('CREATE ROLE %I BYPASSRLS CREATEROLE CREATEDB', 'recordant_probe_login_' || pg_backend_pid());
                 EXECUTE format('GRANT recordant_purge TO %I', 'recordant_probe_login_' || pg_backend_pid());
                 EXECUTE format('ALTER TABLE documents OWNER TO %I', 'recordant_probe_login_' || pg_backend_pid());
             END
             $$",
        )
        .unprepared()
        .await?;
        let name: String = db::query!(tx, "SELECT 'recordant_probe_login_' || pg_backend_pid()")
            .scalar()
            .await?
            .expect("probe name");
        Ok(name)
    })
    .await;
    // The role is created inside the test's transaction, which rolls back.
    let name = problems?;
    let problems = login_problems(&name).await?;

    assert_eq!(
        problems,
        [
            "is not recordant_app",
            "can bypass row-level security",
            "can create roles",
            "can create databases",
            "is a member of role recordant_purge",
            "owns 1 tables, views or sequences",
        ]
    );
    assert_eq!(
        login_problems("no_such_role").await?,
        ["does not exist", "is not recordant_app"]
    );

    Ok(())
}

#[laravel::test]
async fn the_command_fails_for_the_test_login(app: Application) {
    // Tests connect as a superuser: exactly the login production must never use.
    app.command("db:check-login")
        .await
        .assert_failed()
        .assert_error_output_contains("is a superuser")
        .assert_error_output_contains("Not safe to run the app");
}
