//! W1.10 (D-148): passwords in our Security log. A change on the Account
//! page, a reset link asked for (with no person for an address without an
//! account, and never the address typed) and a reset done each leave a row.
//! A change whose row cannot be written answers an error.

mod support;

use app::models::User;
use app::testing::{fixtures, look_alike};
use laravel::auth::ResetPasswordEmail;
use laravel::db;
use laravel::http::client;
use laravel::mail;
use laravel::testing::prelude::*;
use support::security::rows;

const NEW: &str = "violet tractor sings quietly";

/// The breach service, answering that no password was breached.
fn no_breaches() -> client::HttpFake {
    client::fake().with(
        "api.pwnedpasswords.com/range/*",
        "0018A45C4D1DEF81644B54AB7F969B88D65:0\r\n",
    )
}

/// The log's password rows, as (event, person).
async fn password_rows() -> laravel::Result<Vec<(String, Option<i64>)>> {
    let mut found: Vec<_> = rows()
        .await?
        .into_iter()
        .filter(|row| row.event.starts_with("password."))
        .map(|row| (row.event, row.actor))
        .collect();
    found.sort();
    Ok(found)
}

fn by(event: &str, user: Option<&User>) -> (String, Option<i64>) {
    (event.to_owned(), user.map(|user| user.id))
}

#[laravel::test]
async fn a_change_on_the_account_page_is_logged(app: Application) -> laravel::Result<()> {
    let _breaches = no_breaches();
    let pair = look_alike::create().await?;
    let device = fixtures::sign_in(&app, &pair.both, fixtures::PASSWORD).await?;

    app.post("/account/password")
        .with_cookies_from(&device)
        .from("/account")
        .form([
            ("current_password", fixtures::PASSWORD),
            ("password", NEW),
            ("password_confirmation", NEW),
        ])
        .await
        .assert_redirect_to("/account");

    assert_eq!(
        password_rows().await?,
        [by("password.changed", Some(&pair.both))]
    );
    Ok(())
}

#[laravel::test]
async fn a_reset_asked_for_and_done_is_logged(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let _breaches = no_breaches();
    let alice = fixtures::user("Alice", "alice@acme.test").await?;

    for email in ["alice@acme.test", "nobody@acme.test"] {
        app.post("/forgot-password")
            .from("/forgot-password")
            .form([("email", email)])
            .await
            .assert_redirect();
    }
    let token = mail
        .queued::<ResetPasswordEmail>()
        .last()
        .expect("a reset email")
        .mailable()
        .token
        .clone();
    app.post("/reset-password")
        .from(&format!("/reset-password/{token}?email=alice@acme.test"))
        .form([
            ("token", token.as_str()),
            ("email", "alice@acme.test"),
            ("password", NEW),
            ("password_confirmation", NEW),
        ])
        .await
        .assert_redirect_to("/login");

    assert_eq!(
        password_rows().await?,
        [
            by("password.reset", Some(&alice)),
            by("password.reset_requested", None),
            by("password.reset_requested", Some(&alice)),
        ]
    );
    let typed: Option<i64> = db::query!(
        "SELECT count(*) FROM security_log
         WHERE concat_ws(' ', event, reason, device) ILIKE '%nobody%'"
    )
    .scalar()
    .await?;
    assert_eq!(typed, Some(0));
    Ok(())
}

/// The password is changed, but without the row the answer is an error.
#[laravel::test]
async fn a_change_without_its_row_answers_an_error(app: Application) -> laravel::Result<()> {
    let _breaches = no_breaches();
    let pair = look_alike::create().await?;
    let device = fixtures::sign_in(&app, &pair.both, fixtures::PASSWORD).await?;
    db::query!(
        "ALTER TABLE security_log
         ADD CONSTRAINT no_changes CHECK (event <> 'password.changed') NOT VALID"
    )
    .statement()
    .await?;

    let refused = app
        .post("/account/password")
        .with_cookies_from(&device)
        .from("/account")
        .form([
            ("current_password", fixtures::PASSWORD),
            ("password", NEW),
            ("password_confirmation", NEW),
        ])
        .await;
    assert!(refused.status().is_server_error(), "{}", refused.status());
    Ok(())
}
