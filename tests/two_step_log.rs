//! W1.10 (D-148): changes to two-step sign-in, in our Security log. Setting
//! up, replacing and removing the app, adding and removing passkeys, new
//! recovery codes, and a reset by an admin or by `mfa:reset` each leave a
//! row naming the person. A change whose row cannot be written answers an
//! error.

mod support;

use app::factors;
use app::models::User;
use app::passkeys;
use app::testing::{fixtures, look_alike, reentered};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use support::passkey::Device;
use support::security::rows;

/// The log's rows other than sign-in's, as (event, person, about whom,
/// company).
async fn change_rows() -> laravel::Result<Vec<(String, Option<i64>, Option<i64>, Option<Ulid>)>> {
    let mut found: Vec<_> = rows()
        .await?
        .into_iter()
        .filter(|row| !row.event.starts_with("sign_in."))
        .map(|row| (row.event, row.actor, row.subject_user, row.company))
        .collect();
    found.sort();
    Ok(found)
}

fn by(event: &str, user: &User) -> (String, Option<i64>, Option<i64>, Option<Ulid>) {
    (event.to_owned(), Some(user.id), None, None)
}

/// Sessions in the database, as production keeps them, so a reset's
/// sign-out everywhere works as it does there.
fn app_with_database_sessions() -> Application {
    app::testing::configure()
        .with_envs([("SESSION_DRIVER", "database")])
        .create()
}

async fn reenter(app: &Application, device: &TestResponse) {
    app.post("/confirm-password")
        .from("/account")
        .with_cookies_from(device)
        .form([("current_password", fixtures::PASSWORD)])
        .await
        .assert_redirect_to("/account");
}

/// Set up or replace the app from the Account page, with a code from the
/// new one.
async fn new_app(app: &Application, device: &TestResponse) -> laravel::Result<()> {
    app.post("/account/authenticator")
        .with_cookies_from(device)
        .from("/account")
        .await
        .assert_redirect_to("/account");
    let secret = app
        .get("/account")
        .with_cookies_from(device)
        .await
        .assert_inertia()
        .prop("new_app")
        .and_then(|new| {
            new.get("secret")
                .and_then(|s| s.as_str())
                .map(str::to_owned)
        })
        .ok_or_else(|| laravel::Error::msg("no new app"))?;
    let code = app::mfa::code_at(&secret, app::mfa::now())?;
    app.post("/account/authenticator/confirm")
        .with_cookies_from(device)
        .from("/account")
        .form([("code", code.as_str())])
        .await
        .assert_redirect_to("/account");
    Ok(())
}

async fn add_passkey(
    app: &Application,
    device: &TestResponse,
    phone: &mut Device,
    name: &str,
) -> laravel::Result<()> {
    let options = app
        .post("/account/passkeys/options")
        .with_cookies_from(device)
        .header("Accept", "application/json")
        .await
        .assert_ok()
        .json();
    let credential = phone.register(&options).await;
    app.post("/account/passkeys")
        .with_cookies_from(device)
        .from("/account")
        .form([
            ("name", name.to_owned()),
            ("credential", credential.to_string()),
        ])
        .await
        .assert_redirect_to("/account");
    Ok(())
}

#[laravel::test]
async fn changes_on_the_account_page_are_logged(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let maria = &pair.both;
    let device = fixtures::sign_in(&app, maria, fixtures::PASSWORD).await?;
    reenter(&app, &device).await;

    app.post("/account/recovery-codes")
        .with_cookies_from(&device)
        .from("/account")
        .await
        .assert_redirect_to("/account");
    new_app(&app, &device).await?;
    let mut phone = Device::new();
    add_passkey(&app, &device, &mut phone, "Phone").await?;
    let id = passkeys::of(maria.id).await?[0].id;
    app.delete(format!("/account/passkeys/{id}"))
        .with_cookies_from(&device)
        .from("/account")
        .await
        .assert_redirect_to("/account");

    // Ten changes a minute at most.
    app.travel(61.seconds());
    add_passkey(&app, &device, &mut phone, "Laptop").await?;
    app.delete("/account/authenticator")
        .with_cookies_from(&device)
        .from("/account")
        .await
        .assert_redirect_to("/account");
    new_app(&app, &device).await?;

    assert_eq!(
        change_rows().await?,
        [
            by("two_step.app_removed", maria),
            by("two_step.app_replaced", maria),
            by("two_step.app_set_up", maria),
            by("two_step.passkey_added", maria),
            by("two_step.passkey_added", maria),
            by("two_step.passkey_removed", maria),
            by("two_step.recovery_codes_replaced", maria),
        ]
    );
    Ok(())
}

/// At a first sign-in the app or passkey set up is a change too.
#[laravel::test]
async fn a_second_step_set_up_at_sign_in_is_logged(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@luzon.test").await?;
    let step = app
        .post("/login")
        .form([
            ("email", "ana@luzon.test"),
            ("password", fixtures::PASSWORD),
        ])
        .await;
    step.assert_redirect_to("/mfa/setup");
    let setup = app.get("/mfa/setup").with_cookies_from(&step).await;
    let secret = setup
        .assert_inertia()
        .prop("secret")
        .and_then(|v| v.as_str().map(str::to_owned))
        .ok_or_else(|| laravel::Error::msg("no secret"))?;
    let code = app::mfa::code_at(&secret, app::mfa::now())?;
    app.post("/mfa/setup")
        .with_cookies_from(&setup)
        .form([("code", code.as_str())])
        .await
        .assert_redirect_to("/mfa/recovery-codes");

    let ben = fixtures::user("Ben", "ben@luzon.test").await?;
    let step = app
        .post("/login")
        .form([
            ("email", "ben@luzon.test"),
            ("password", fixtures::PASSWORD),
        ])
        .await;
    let options = app
        .post("/mfa/setup/passkey/options")
        .with_cookies_from(&step)
        .header("Accept", "application/json")
        .await
        .assert_ok()
        .json();
    let credential = Device::new().register(&options).await;
    app.post("/mfa/setup/passkey")
        .with_cookies_from(&step)
        .from("/mfa/setup")
        .form([
            ("name", "Phone".to_owned()),
            ("credential", credential.to_string()),
        ])
        .await
        .assert_redirect_to("/mfa/recovery-codes");

    assert_eq!(
        change_rows().await?,
        [
            by("two_step.app_set_up", &ana),
            by("two_step.passkey_added", &ben),
        ]
    );
    Ok(())
}

#[laravel::test(app = app_with_database_sessions)]
async fn resets_by_an_admin_and_by_an_operator_are_logged(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let admin = fixtures::user("Rosa", "rosa@luzon.test").await?;
    fixtures::member(pair.a.company, admin.id, "Admin").await?;
    let jose = User::with_email(pair.a.colleague_email)
        .await?
        .ok_or_else(|| laravel::Error::msg("no colleague"))?;
    fixtures::sign_in(&app, &jose, fixtures::PASSWORD).await?;
    fixtures::sign_in(&app, &pair.both, fixtures::PASSWORD).await?;

    factors::reset_member(&reentered(), pair.a.company, admin.id, jose.id).await?;
    app.command_args(["mfa:reset", pair.both.email.as_str()])
        .await
        .assert_successful();

    assert_eq!(
        change_rows().await?,
        [
            (
                "two_step.reset_by_admin".to_owned(),
                Some(admin.id),
                Some(jose.id),
                Some(pair.a.company),
            ),
            (
                "two_step.reset_by_operator".to_owned(),
                None,
                Some(pair.both.id),
                None,
            ),
        ]
    );
    Ok(())
}

/// The codes are replaced, but without the row the answer is an error, and
/// the failure is reported.
#[laravel::test]
async fn a_change_without_its_row_answers_an_error(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let device = fixtures::sign_in(&app, &pair.both, fixtures::PASSWORD).await?;
    reenter(&app, &device).await;
    db::query!(
        "ALTER TABLE security_log
         ADD CONSTRAINT no_changes CHECK (event NOT LIKE 'two_step.%') NOT VALID"
    )
    .statement()
    .await?;

    let refused = app
        .post("/account/recovery-codes")
        .with_cookies_from(&device)
        .from("/account")
        .await;
    assert!(refused.status().is_server_error(), "{}", refused.status());
    Ok(())
}
