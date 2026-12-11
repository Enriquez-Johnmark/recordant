//! W1.6 (F1.5, D-144): replacing the authenticator app from the Account
//! page. It needs a password re-entry to start and to finish; a code from
//! the new app finishes it; the old app works until then and not after; an
//! unfinished replacement belongs to the device that started it.

use app::models::User;
use app::reentry::NEEDED;
use app::testing::{fixtures, reentered};
use app::{mfa, recovery};
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

/// Give `user` an app and codes; return the app's secret.
async fn enrol(user: &User) -> laravel::Result<String> {
    let secret = mfa::new_secret();
    let encrypted = mfa::encrypt(&secret)?;
    db::query!(
        "UPDATE users SET mfa_secret = {encrypted}, mfa_confirmed_at = now(), mfa_last_step = NULL
         WHERE id = {user.id}"
    )
    .update()
    .await?;
    recovery::replace(&reentered(), user.id).await?;
    Ok(secret)
}

/// Sign in with the password and a code from `secret`.
async fn sign_in(app: &Application, email: &str, secret: &str) -> TestResponse {
    let step = app
        .post("/login")
        .form([("email", email), ("password", fixtures::PASSWORD)])
        .await;
    let code = mfa::code_at(secret, mfa::now()).expect("a code");
    app.post("/login/mfa")
        .with_cookies_from(&step)
        .form([("code", code.as_str())])
        .await
}

async fn stored_secret(user: &User) -> laravel::Result<String> {
    let stored: Option<String> = db::query!("SELECT mfa_secret FROM users WHERE id = {user.id}")
        .scalar()
        .await?;
    mfa::decrypt(&stored.expect("a secret"))
}

fn new_secret(page: &TestResponse) -> Option<String> {
    page.assert_inertia().prop("new_app").and_then(|app| {
        app.get("secret")
            .and_then(|s| s.as_str())
            .map(str::to_owned)
    })
}

async fn start(app: &Application, device: &TestResponse) -> TestResponse {
    app.post("/account/authenticator")
        .with_cookies_from(device)
        .from("/account")
        .await
}

async fn confirm(app: &Application, device: &TestResponse, code: &str) -> TestResponse {
    app.post("/account/authenticator/confirm")
        .with_cookies_from(device)
        .from("/account")
        .form([("code", code)])
        .await
}

#[laravel::test]
async fn a_code_from_the_new_app_replaces_the_old_one(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let ben = fixtures::user("Ben", "ben@example.test").await?;
    let old = enrol(&ana).await?;
    let bens = enrol(&ben).await?;
    let device = sign_in(&app, "ana@example.test", &old).await;
    device.assert_redirect_to("/inbox");

    start(&app, &device).await.assert_redirect_to("/account");
    let page = app.get("/account").with_cookies_from(&device).await;
    page.assert_inertia().has("new_app.qr");
    let new = new_secret(&page).expect("a new secret on the page");
    assert_ne!(new, old);
    assert_eq!(
        stored_secret(&ana).await?,
        old,
        "nothing changes before the code"
    );

    // A wrong code, or one from the old app, does not finish it.
    confirm(&app, &device, "000000")
        .await
        .assert_invalid_messages(&[("code", "isn't valid")]);
    let old_code = mfa::code_at(&old, mfa::now())?;
    confirm(&app, &device, &old_code)
        .await
        .assert_invalid(&["code"]);
    assert_eq!(stored_secret(&ana).await?, old);

    let code = mfa::code_at(&new, mfa::now())?;
    let done = confirm(&app, &device, &code).await;
    done.assert_redirect_to("/account");
    assert_eq!(stored_secret(&ana).await?, new);
    let page = app.get("/account").with_cookies_from(&done).await;
    page.assert_inertia()
        .equals("new_app", serde_json::Value::Null)
        .flash(
            "status",
            "Your authenticator app has been replaced. Codes from the old one no longer work.",
        );

    // The code that proved it cannot sign in again; after it, the old app
    // no longer works and the new one does. Ben's app is untouched.
    let step = app
        .post("/login")
        .form([
            ("email", "ana@example.test"),
            ("password", fixtures::PASSWORD),
        ])
        .await;
    app.post("/login/mfa")
        .with_cookies_from(&step)
        .from("/login/mfa")
        .form([("code", code.as_str())])
        .await
        .assert_invalid(&["code"]);
    app.travel(31.seconds());
    app.post("/login/mfa")
        .with_cookies_from(&step)
        .from("/login/mfa")
        .form([("code", mfa::code_at(&old, mfa::now())?.as_str())])
        .await
        .assert_invalid(&["code"]);
    sign_in(&app, "ana@example.test", &new)
        .await
        .assert_redirect_to("/inbox");
    assert_eq!(stored_secret(&ben).await?, bens);

    Ok(())
}

#[laravel::test]
async fn starting_and_finishing_need_a_reentry(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let old = enrol(&ana).await?;
    let device = sign_in(&app, "ana@example.test", &old).await;

    app.travel(11.minutes());
    start(&app, &device)
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    let page = app.get("/account").with_cookies_from(&device).await;
    assert_eq!(new_secret(&page), None);

    // Started inside the ten minutes, but finished after them.
    app.post("/confirm-password")
        .with_cookies_from(&device)
        .from("/account")
        .form([("current_password", fixtures::PASSWORD)])
        .await
        .assert_redirect_to("/account");
    start(&app, &device).await.assert_redirect_to("/account");
    let new =
        new_secret(&app.get("/account").with_cookies_from(&device).await).expect("a new secret");
    app.travel(11.minutes());
    confirm(&app, &device, &mfa::code_at(&new, mfa::now())?)
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    assert_eq!(stored_secret(&ana).await?, old);

    Ok(())
}

#[laravel::test]
async fn a_replacement_is_the_starting_devices_until_it_is_cancelled(
    app: Application,
) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let old = enrol(&ana).await?;
    let laptop = sign_in(&app, "ana@example.test", &old).await;
    app.travel(31.seconds());
    let phone = sign_in(&app, "ana@example.test", &old).await;

    start(&app, &laptop).await.assert_redirect_to("/account");
    let new =
        new_secret(&app.get("/account").with_cookies_from(&laptop).await).expect("a new secret");

    // The phone neither sees it nor can finish it.
    assert_eq!(
        new_secret(&app.get("/account").with_cookies_from(&phone).await),
        None
    );
    confirm(&app, &phone, &mfa::code_at(&new, mfa::now())?)
        .await
        .assert_redirect_to("/account");
    assert_eq!(stored_secret(&ana).await?, old);

    // Cancelled, it is gone, and a code for it changes nothing.
    app.post("/account/authenticator/cancel")
        .with_cookies_from(&laptop)
        .await
        .assert_redirect_to("/account");
    assert_eq!(
        new_secret(&app.get("/account").with_cookies_from(&laptop).await),
        None
    );
    confirm(&app, &laptop, &mfa::code_at(&new, mfa::now())?)
        .await
        .assert_redirect_to("/account");
    assert_eq!(stored_secret(&ana).await?, old);

    Ok(())
}
