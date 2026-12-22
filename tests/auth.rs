//! D-122 criterion 4: password, then an authenticator code; 60-minute idle.

use app::models::User;
use app::testing::{fixtures, reentered};
use app::{mfa, recovery};
use laravel::db;
use laravel::testing::prelude::*;

async fn user(email: &str) -> laravel::Result<User> {
    fixtures::user("Alice", email).await
}

/// Set `user` up as someone who has signed in before: a confirmed
/// authenticator secret and recovery codes. Returns the plain secret.
async fn enrol(user: &User) -> laravel::Result<String> {
    recovery::replace(&reentered(), user.id).await?;
    let secret = mfa::new_secret();
    let encrypted = mfa::encrypt(&secret)?;
    db::query!(
        "UPDATE users SET mfa_secret = {encrypted}, mfa_confirmed_at = now() WHERE id = {user.id}"
    )
    .update()
    .await?;
    Ok(secret)
}

#[laravel::test]
async fn a_password_alone_does_not_sign_in(app: Application) -> laravel::Result<()> {
    let alice = user("alice@acme.test").await?;
    enrol(&alice).await?;

    app.post("/login")
        .form([
            ("email", "alice@acme.test"),
            ("password", "correct horse battery"),
        ])
        .await
        .assert_redirect_to("/login/mfa")
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn a_wrong_password_is_rejected(app: Application) -> laravel::Result<()> {
    user("alice@acme.test").await?;

    app.post("/login")
        .from("/login")
        .form([("email", "alice@acme.test"), ("password", "nope")])
        .await
        .assert_invalid(&["email"])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn password_then_code_signs_in(app: Application) -> laravel::Result<()> {
    let alice = user("alice@acme.test").await?;
    let secret = enrol(&alice).await?;

    let password = app
        .post("/login")
        .form([
            ("email", "alice@acme.test"),
            ("password", "correct horse battery"),
        ])
        .await;
    let code = mfa::code_at(&secret, mfa::now())?;

    app.post("/login/mfa")
        .with_cookies_from(&password)
        .form([("code", code.as_str())])
        .await
        .assert_redirect_to("/inbox")
        .assert_authenticated_as(&alice);

    Ok(())
}

#[laravel::test]
async fn a_wrong_code_is_rejected(app: Application) -> laravel::Result<()> {
    let alice = user("alice@acme.test").await?;
    enrol(&alice).await?;

    let password = app
        .post("/login")
        .form([
            ("email", "alice@acme.test"),
            ("password", "correct horse battery"),
        ])
        .await;

    app.post("/login/mfa")
        .with_cookies_from(&password)
        .from("/login/mfa")
        .form([("code", "000000")])
        .await
        .assert_invalid(&["code"])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn a_code_cannot_be_used_twice(app: Application) -> laravel::Result<()> {
    let alice = user("alice@acme.test").await?;
    let secret = enrol(&alice).await?;
    let code = mfa::code_at(&secret, mfa::now())?;

    let first = app
        .post("/login")
        .form([
            ("email", "alice@acme.test"),
            ("password", "correct horse battery"),
        ])
        .await;
    app.post("/login/mfa")
        .with_cookies_from(&first)
        .form([("code", code.as_str())])
        .await
        .assert_authenticated();

    let second = app
        .post("/login")
        .form([
            ("email", "alice@acme.test"),
            ("password", "correct horse battery"),
        ])
        .await;
    app.post("/login/mfa")
        .with_cookies_from(&second)
        .form([("code", code.as_str())])
        .await
        .assert_invalid(&["code"])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn the_code_step_expires_after_five_minutes(app: Application) -> laravel::Result<()> {
    let alice = user("alice@acme.test").await?;
    let secret = enrol(&alice).await?;

    let password = app
        .post("/login")
        .form([
            ("email", "alice@acme.test"),
            ("password", "correct horse battery"),
        ])
        .await;
    app.travel(6.minutes());
    let code = mfa::code_at(&secret, mfa::now())?;

    app.post("/login/mfa")
        .with_cookies_from(&password)
        .form([("code", code.as_str())])
        .await
        .assert_redirect_to("/login")
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn first_sign_in_enrols_an_authenticator(app: Application) -> laravel::Result<()> {
    let alice = user("alice@acme.test").await?;

    let password = app
        .post("/login")
        .form([
            ("email", "alice@acme.test"),
            ("password", "correct horse battery"),
        ])
        .await;
    password.assert_redirect_to("/mfa/setup").assert_guest();

    let setup = app.get("/mfa/setup").with_cookies_from(&password).await;
    setup
        .assert_inertia()
        .component("auth/MfaSetup")
        .has("qr")
        .has("secret");
    let secret = setup
        .assert_inertia()
        .prop("secret")
        .and_then(|v| v.as_str())
        .expect("secret prop")
        .to_owned();
    // It waits encrypted, so whoever reads the sessions cannot make codes
    // (Q6, D-177).
    setup.assert_session_where("mfa.setup_secret", |stored: String| {
        !stored.contains(&secret)
            && laravel::crypt::decrypt_string(&stored).is_ok_and(|opened| opened == secret)
    });

    let code = mfa::code_at(&secret, mfa::now())?;
    let enrolled = app
        .post("/mfa/setup")
        .with_cookies_from(&setup)
        .form([("code", code.as_str())])
        .await;
    enrolled
        .assert_redirect_to("/mfa/recovery-codes")
        .assert_guest();

    // Then ten recovery codes, once; signed in when they are saved (D-144).
    let codes = app
        .get("/mfa/recovery-codes")
        .with_cookies_from(&enrolled)
        .await;
    codes
        .assert_inertia()
        .component("auth/RecoveryCodes")
        .has_count("codes", 10);
    app.post("/mfa/recovery-codes")
        .with_cookies_from(&codes)
        .form([("saved", "1")])
        .await
        .assert_redirect_to("/inbox")
        .assert_authenticated_as(&alice);
    assert_eq!(recovery::remaining(alice.id).await?, 10);

    let stored: Option<String> = db::query!("SELECT mfa_secret FROM users WHERE id = {alice.id}")
        .scalar()
        .await?;
    let stored = stored.expect("secret stored");
    assert_ne!(stored, secret, "the secret is stored encrypted");
    assert_eq!(mfa::decrypt(&stored)?, secret);

    Ok(())
}

#[laravel::test]
async fn guests_cannot_reach_the_inbox(app: Application) {
    app.get("/inbox").await.assert_redirect_to("/login");
}

#[laravel::test]
async fn sessions_end_after_60_idle_minutes(app: Application) -> laravel::Result<()> {
    let alice = user("alice@acme.test").await?;
    let secret = enrol(&alice).await?;
    let company = fixtures::company("Acme", "acme").await?;
    fixtures::member(company, alice.id, "Staff").await?;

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

/// Sign in with the password only, returning the response that carries the
/// half-signed-in session.
async fn password_step(app: &Application, email: &str) -> laravel::testing::TestResponse {
    app.post("/login")
        .form([("email", email), ("password", "correct horse battery")])
        .await
}

#[laravel::test]
async fn wrong_codes_are_locked_out_after_five_tries(app: Application) -> laravel::Result<()> {
    let alice = user("alice@acme.test").await?;
    let secret = enrol(&alice).await?;
    let password = password_step(&app, "alice@acme.test").await;

    for _ in 0..5 {
        app.post("/login/mfa")
            .with_cookies_from(&password)
            .from("/login/mfa")
            .form([("code", "000000")])
            .await
            .assert_invalid(&["code"]);
    }

    // The sixth try is refused even with the right code.
    let code = mfa::code_at(&secret, mfa::now())?;
    app.post("/login/mfa")
        .with_cookies_from(&password)
        .form([("code", code.as_str())])
        .await
        .assert_status(429)
        .assert_guest();

    // After a minute the right code works again.
    app.travel(61.seconds());
    let code = mfa::code_at(&secret, mfa::now())?;
    app.post("/login/mfa")
        .with_cookies_from(&password)
        .form([("code", code.as_str())])
        .await
        .assert_redirect_to("/inbox")
        .assert_authenticated_as(&alice);

    Ok(())
}

#[laravel::test]
async fn wrong_passwords_are_locked_out_after_five_tries(app: Application) -> laravel::Result<()> {
    user("alice@acme.test").await?;

    for _ in 0..5 {
        app.post("/login")
            .from("/login")
            .form([("email", "alice@acme.test"), ("password", "nope")])
            .await
            .assert_invalid(&["email"]);
    }

    // The right password is refused while locked out, whatever the letter case.
    for email in ["alice@acme.test", "Alice@Acme.test", "ALICE@ACME.TEST"] {
        app.post("/login")
            .form([("email", email), ("password", "correct horse battery")])
            .await
            .assert_status(429)
            .assert_guest();
    }

    Ok(())
}

#[laravel::test]
async fn the_code_steps_need_the_password_step_first(app: Application) -> laravel::Result<()> {
    app.get("/login/mfa").await.assert_redirect_to("/login");
    app.get("/mfa/setup").await.assert_redirect_to("/login");
    app.post("/login/mfa")
        .form([("code", "123456")])
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    app.post("/mfa/setup")
        .form([("code", "123456")])
        .await
        .assert_redirect_to("/login")
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn each_user_is_sent_to_the_right_code_step(app: Application) -> laravel::Result<()> {
    // Not enrolled yet: the challenge sends them to set up an authenticator.
    user("new@acme.test").await?;
    let new = password_step(&app, "new@acme.test").await;
    app.get("/login/mfa")
        .with_cookies_from(&new)
        .await
        .assert_redirect_to("/mfa/setup");
    app.post("/login/mfa")
        .with_cookies_from(&new)
        .form([("code", "123456")])
        .await
        .assert_redirect_to("/mfa/setup")
        .assert_guest();

    // Enrolled: setup is skipped and the challenge page is shown.
    let alice = user("alice@acme.test").await?;
    enrol(&alice).await?;
    let enrolled = password_step(&app, "alice@acme.test").await;
    app.get("/mfa/setup")
        .with_cookies_from(&enrolled)
        .await
        .assert_redirect_to("/login/mfa");
    app.get("/login/mfa")
        .with_cookies_from(&enrolled)
        .await
        .assert_inertia()
        .component("auth/MfaChallenge");

    Ok(())
}

#[laravel::test]
async fn enrolment_refuses_a_wrong_code_and_needs_its_secret(
    app: Application,
) -> laravel::Result<()> {
    let bob = user("bob@acme.test").await?;
    let password = password_step(&app, "bob@acme.test").await;

    // Confirming before the setup page has made a secret goes back to it.
    app.post("/mfa/setup")
        .with_cookies_from(&password)
        .form([("code", "123456")])
        .await
        .assert_redirect_to("/mfa/setup")
        .assert_guest();

    let setup = app.get("/mfa/setup").with_cookies_from(&password).await;
    app.post("/mfa/setup")
        .with_cookies_from(&setup)
        .from("/mfa/setup")
        .form([("code", "000000")])
        .await
        .assert_invalid(&["code"])
        .assert_guest();

    // Nothing was enrolled.
    app.assert_database_has("users", json!({ "id": bob.id, "mfa_confirmed_at": null }))
        .await;

    Ok(())
}

#[laravel::test]
async fn signing_out_ends_the_session(app: Application) -> laravel::Result<()> {
    let alice = user("alice@acme.test").await?;
    let secret = enrol(&alice).await?;
    let password = password_step(&app, "alice@acme.test").await;
    let code = mfa::code_at(&secret, mfa::now())?;
    let signed_in = app
        .post("/login/mfa")
        .with_cookies_from(&password)
        .form([("code", code.as_str())])
        .await;
    signed_in.assert_authenticated_as(&alice);

    let out = app.post("/logout").with_cookies_from(&signed_in).await;
    out.assert_redirect_to("/").assert_guest();

    // The old session cookie no longer opens the Inbox.
    app.get("/inbox")
        .with_cookies_from(&signed_in)
        .await
        .assert_redirect_to("/login");

    Ok(())
}
