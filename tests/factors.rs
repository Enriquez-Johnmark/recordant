//! W1.6 (D-144): resetting someone's two-step sign-in. A company admin may
//! reset a member who belongs to no other company, with a re-entry; it is
//! logged; an operator resets anyone else with `mfa:reset`. A reset removes
//! the app, the passkeys and the recovery codes and signs the person out
//! everywhere.

use app::factors::{self, ELSEWHERE, ONESELF};
use app::models::User;
use app::recovery;
use app::testing::{fixtures, look_alike, reentered};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// Sessions in the database, as production keeps them, so signing out
/// everywhere can be seen.
fn app_with_database_sessions() -> Application {
    app::testing::configure()
        .with_envs([("SESSION_DRIVER", "database")])
        .create()
}

/// The queue in the database too, so putting something on it can fail.
fn app_with_a_kept_queue() -> Application {
    app::testing::configure()
        .with_envs([
            ("SESSION_DRIVER", "database"),
            ("QUEUE_CONNECTION", "database"),
        ])
        .create()
}

async fn person(company: Ulid, name: &str, email: &str, role: &str) -> laravel::Result<User> {
    let user = fixtures::user(name, email).await?;
    fixtures::member(company, user.id, role).await?;
    Ok(user)
}

/// Sign `user` in on a device, and give them a passkey, recovery codes and
/// a remember-me token besides the app the sign-in sets up.
async fn with_every_way_in(app: &Application, user: &User) -> laravel::Result<TestResponse> {
    let device = fixtures::sign_in(app, user, fixtures::PASSWORD).await?;
    let id = str::ulid();
    let credential_id = format!("credential-of-{}", user.id);
    db::query!(
        "INSERT INTO passkeys (id, user_id, credential_id, name, credential)
         VALUES ({id}, {user.id}, {credential_id}, 'Phone', '{{}}'::jsonb)"
    )
    .insert()
    .await?;
    recovery::replace(&reentered(), user.id).await?;
    db::query!("UPDATE users SET remember_token = 'remembered' WHERE id = {user.id}")
        .update()
        .await?;
    Ok(device)
}

/// What `user` can finish signing in with, and where they are signed in:
/// (app, passkeys, recovery codes, sessions, remember-me token).
async fn ways_in(user: &User) -> laravel::Result<(bool, i64, i64, i64, bool)> {
    let row = db::query!(
        "SELECT u.mfa_secret IS NOT NULL AND u.mfa_confirmed_at IS NOT NULL AS app,
                (SELECT count(*) FROM passkeys WHERE user_id = u.id) AS passkeys,
                (SELECT count(*) FROM recovery_codes WHERE user_id = u.id) AS codes,
                (SELECT count(*) FROM sessions WHERE user_id = u.id) AS sessions,
                u.remember_token IS NOT NULL AS remembered
         FROM users u WHERE u.id = {user.id}"
    )
    .select()
    .await?;
    let row = &row[0];
    Ok((
        row.try_get("app")?,
        row.try_get("passkeys")?,
        row.try_get("codes")?,
        row.try_get("sessions")?,
        row.try_get("remembered")?,
    ))
}

const UNTOUCHED: (bool, i64, i64, i64, bool) = (true, 1, 10, 1, true);
const RESET: (bool, i64, i64, i64, bool) = (false, 0, 0, 0, false);

/// The company's two-step reset log entries: (actor, detail).
async fn log(company: Ulid) -> laravel::Result<Vec<(Option<i64>, Value)>> {
    let rows = db::query!(
        "SELECT l.actor_id, p.payload::text AS detail
         FROM activity_log l LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {company} AND l.action = 'member.two_step_reset'
         ORDER BY (SELECT c.position FROM activity_chain c WHERE c.company_id = l.company_id AND c.entry_id = l.id)"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            let detail: String = row.try_get("detail")?;
            Ok((
                row.try_get("actor_id")?,
                serde_json::from_str(&detail).expect("json"),
            ))
        })
        .collect()
}

#[track_caller]
fn refused<T: std::fmt::Debug>(result: laravel::Result<T>, status: u16, reason: &str) {
    match result {
        Ok(value) => panic!("expected {status}, but it succeeded: {value:?}"),
        Err(error) => {
            assert_eq!(error.status().as_u16(), status, "{error:#}");
            assert!(
                format!("{error:#}").contains(reason),
                "expected {reason:?} in {error:#}"
            );
        }
    }
}

#[laravel::test(app = app_with_database_sessions)]
async fn an_admin_resets_a_member_who_lost_every_way_in(app: Application) -> laravel::Result<()> {
    let company = fixtures::company("Luzon Freight", "luzon").await?;
    let rosa = person(company, "Rosa", "rosa@luzon.test", "Admin").await?;
    let ana = person(company, "Ana", "ana@luzon.test", "Staff").await?;
    let ben = person(company, "Ben", "ben@luzon.test", "Staff").await?;
    let anas_device = with_every_way_in(&app, &ana).await?;
    with_every_way_in(&app, &ben).await?;
    app.get("/inbox")
        .with_cookies_from(&anas_device)
        .await
        .assert_ok();
    assert_eq!(ways_in(&ana).await?, UNTOUCHED);

    factors::reset_member(&reentered(), company, rosa.id, ana.id).await?;

    assert_eq!(ways_in(&ana).await?, RESET);
    assert_eq!(ways_in(&ben).await?, UNTOUCHED, "Ben is untouched");
    assert_eq!(
        log(company).await?,
        [(
            Some(rosa.id),
            json!({"user_id": ana.id, "app": true, "passkeys": 1, "recovery_codes_left": 10, "sessions": 1})
        )]
    );

    // She is signed out, and her next sign-in asks her to set up a second
    // step again; her password still works.
    app.get("/inbox")
        .with_cookies_from(&anas_device)
        .await
        .assert_redirect_to("/login");
    app.post("/login")
        .form([
            ("email", "ana@luzon.test"),
            ("password", fixtures::PASSWORD),
        ])
        .await
        .assert_redirect_to("/mfa/setup");

    Ok(())
}

#[laravel::test(app = app_with_database_sessions)]
async fn only_an_admin_resets(app: Application) -> laravel::Result<()> {
    let company = fixtures::company("Luzon Freight", "luzon").await?;
    let ana = person(company, "Ana", "ana@luzon.test", "Staff").await?;
    let ben = person(company, "Ben", "ben@luzon.test", "Staff").await?;
    with_every_way_in(&app, &ben).await?;

    refused(
        factors::reset_member(&reentered(), company, ana.id, ben.id).await,
        403,
        "",
    );
    assert_eq!(ways_in(&ben).await?, UNTOUCHED);
    assert!(log(company).await?.is_empty());

    Ok(())
}

#[laravel::test(app = app_with_database_sessions)]
async fn another_companys_people_are_not_found(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let jose_b = User::query()
        .filter(User::email.eq(pair.b.colleague_email))
        .first()
        .await?
        .expect("Jose of company B");
    with_every_way_in(&app, &jose_b).await?;
    let outsider = fixtures::user("Lia", "lia@example.test").await?;

    // Maria is an admin of both companies, but works in A here: B's Jose
    // and someone of no company are both not found, like nobody at all.
    refused(
        factors::reset_member(&reentered(), pair.a.company, pair.both.id, jose_b.id).await,
        404,
        "",
    );
    refused(
        factors::reset_member(&reentered(), pair.a.company, pair.both.id, outsider.id).await,
        404,
        "",
    );
    refused(
        factors::reset_member(&reentered(), pair.a.company, pair.both.id, i64::MAX).await,
        404,
        "",
    );
    assert_eq!(ways_in(&jose_b).await?, UNTOUCHED);
    assert!(log(pair.a.company).await?.is_empty());
    assert!(log(pair.b.company).await?.is_empty());

    Ok(())
}

#[laravel::test(app = app_with_database_sessions)]
async fn someone_of_two_companies_is_left_to_support(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let rosa = person(pair.a.company, "Rosa", "rosa@delacruz.test", "Admin").await?;
    with_every_way_in(&app, &pair.both).await?;

    // Maria also works for company B: an admin of A must not weaken her
    // way into B.
    refused(
        factors::reset_member(&reentered(), pair.a.company, rosa.id, pair.both.id).await,
        422,
        ELSEWHERE,
    );
    assert_eq!(ways_in(&pair.both).await?, UNTOUCHED);
    assert!(log(pair.a.company).await?.is_empty());

    Ok(())
}

/// Belonging to B in any way that goes on, its client portal or a job there
/// while B is suspended, keeps A's admin from it as well (D-261).
#[laravel::test(app = app_with_database_sessions)]
async fn a_client_portal_and_a_suspended_company_count_as_another(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b, maria) = (pair.a.company, pair.b.company, pair.both.id);
    let lea = person(a, "Lea", "lea@example.test", "Staff").await?;
    let there = fixtures::outside(b, &lea, maria).await?;
    let ben = person(a, "Ben", "ben@example.test", "Staff").await?;
    fixtures::member(b, ben.id, "Staff").await?;
    // B's own admin may still reset someone who belongs to B alone.
    let rosa = person(b, "Rosa", "rosa@example.test", "Staff").await?;
    for user in [&lea, &ben, &rosa] {
        with_every_way_in(&app, user).await?;
    }
    for status in ["active", "suspended"] {
        db::query!(
            "UPDATE companies SET status = {status},
                    suspended_at = CASE WHEN {status} = 'suspended' THEN now() END
             WHERE id = {b}"
        )
        .update()
        .await?;
        for user in [&lea, &ben] {
            refused(
                factors::reset_member(&reentered(), a, maria, user.id).await,
                422,
                ELSEWHERE,
            );
            assert_eq!(ways_in(user).await?, UNTOUCHED, "{} {status}", user.name);
        }
    }
    assert!(log(a).await?.is_empty());

    db::query!("UPDATE companies SET status = 'active', suspended_at = NULL WHERE id = {b}")
        .update()
        .await?;
    factors::reset_member(&reentered(), b, maria, rosa.id).await?;
    assert_eq!(ways_in(&rosa).await?, RESET);
    // Access that ended guards nothing any more.
    db::query!("UPDATE outside_people SET ended_at = now() WHERE id = {there}")
        .update()
        .await?;
    db::query!(
        "UPDATE memberships SET deactivated_at = now(), deactivated_by = {maria}
         WHERE company_id = {b} AND user_id = {ben.id}"
    )
    .update()
    .await?;
    for user in [&lea, &ben] {
        factors::reset_member(&reentered(), a, maria, user.id).await?;
        assert_eq!(ways_in(user).await?, RESET, "{}", user.name);
    }

    Ok(())
}

#[laravel::test(app = app_with_database_sessions)]
async fn an_admin_does_not_reset_themselves(app: Application) -> laravel::Result<()> {
    let company = fixtures::company("Luzon Freight", "luzon").await?;
    let rosa = person(company, "Rosa", "rosa@luzon.test", "Admin").await?;
    with_every_way_in(&app, &rosa).await?;

    refused(
        factors::reset_member(&reentered(), company, rosa.id, rosa.id).await,
        422,
        ONESELF,
    );
    assert_eq!(ways_in(&rosa).await?, UNTOUCHED);

    Ok(())
}

#[laravel::test(app = app_with_database_sessions)]
async fn an_operator_resets_anyone_and_each_company_sees_it(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let device = with_every_way_in(&app, &pair.both).await?;
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;
    with_every_way_in(&app, &sam).await?;
    let jose_a = User::query()
        .filter(User::email.eq(pair.a.colleague_email))
        .first()
        .await?
        .expect("Jose of company A");
    with_every_way_in(&app, &jose_a).await?;

    app.command_args(["mfa:reset", " Maria@Bookkeeping.test "])
        .await
        .assert_successful()
        .assert_error_output_contains("The two-step sign-in of maria@bookkeeping.test is reset");

    assert_eq!(ways_in(&pair.both).await?, RESET);
    assert_eq!(ways_in(&sam).await?, UNTOUCHED);
    assert_eq!(ways_in(&jose_a).await?, UNTOUCHED);
    let entry = json!({
        "user_id": pair.both.id, "by": "operator", "app": true, "passkeys": 1,
        "recovery_codes_left": 10, "sessions": 1
    });
    assert_eq!(log(pair.a.company).await?, [(None, entry.clone())]);
    assert_eq!(log(pair.b.company).await?, [(None, entry)]);
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_redirect_to("/login");

    // Our staff belong to no company: only the security log has it.
    app.command_args(["mfa:reset", "sam@recordant.test"])
        .await
        .assert_successful();
    assert_eq!(ways_in(&sam).await?, RESET);

    Ok(())
}

#[laravel::test(app = app_with_database_sessions)]
async fn an_unknown_address_changes_nothing(app: Application) -> laravel::Result<()> {
    let company = fixtures::company("Luzon Freight", "luzon").await?;
    let ana = person(company, "Ana", "ana@luzon.test", "Staff").await?;
    with_every_way_in(&app, &ana).await?;

    app.command_args(["mfa:reset", "nobody@luzon.test"])
        .await
        .assert_failed()
        .assert_error_output_contains("No account has the email address nobody@luzon.test.");
    assert_eq!(ways_in(&ana).await?, UNTOUCHED);

    Ok(())
}

/// The person is reset and it is logged, even when the email that tells them
/// cannot be queued (W7.1, D-165): the failure is reported to us.
#[laravel::test(app = app_with_a_kept_queue)]
async fn a_reset_stands_when_its_email_cannot_be_queued(app: Application) -> laravel::Result<()> {
    let company = fixtures::company("Luzon Freight", "luzon").await?;
    let rosa = person(company, "Rosa", "rosa@luzon.test", "Admin").await?;
    let ana = person(company, "Ana", "ana@luzon.test", "Staff").await?;
    with_every_way_in(&app, &ana).await?;
    db::query!("ALTER TABLE jobs ADD CONSTRAINT no_jobs CHECK (false) NOT VALID")
        .statement()
        .await?;

    app.post(format!("/people/{}/two-step-reset", ana.id))
        .acting_as(&rosa)
        .with_session(json!({
            "company_id": company.to_string(),
            "reentry.confirmed_at": laravel::now().timestamp().as_second(),
        }))
        .await
        .assert_redirect_to("/people")
        .assert_reported::<db::DatabaseError>();
    assert_eq!(ways_in(&ana).await?, RESET);
    Ok(())
}
