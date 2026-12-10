//! W1.3: password reset by an emailed link, and the rules for a new password.
//! The breach service is faked in every test, so none reaches the network.

use app::http::handlers::passwords::LINK_SENT;
use app::models::User;
use app::testing::fixtures;
use laravel::auth::ResetPasswordEmail;
use laravel::http::client;
use laravel::mail;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

/// A password that passes every rule, unless the breach fake says otherwise.
const NEW: &str = "violet tractor sings quietly";
/// Another good one, for a second try with a used link.
const SECOND: &str = "another quiet tractor song";
/// One of the most common passwords of 12 characters or more.
const COMMON: &str = "qwertyuiop123";

async fn alice() -> laravel::Result<User> {
    fixtures::user("Alice", "alice@acme.test").await
}

/// The breach service, answering that no password was breached.
fn no_breaches() -> client::HttpFake {
    client::fake().with(
        "api.pwnedpasswords.com/range/*",
        "0018A45C4D1DEF81644B54AB7F969B88D65:0\r\n",
    )
}

/// SHA-1 of [`NEW`], worked out outside the code under test, split as the
/// range API splits it: the five characters sent, and the rest.
const NEW_SHA1_PREFIX: &str = "55E9E";
const NEW_SHA1_SUFFIX: &str = "9A824D4337A04E63C5B373A612702061E7E";

/// The breach service, answering that [`NEW`] was seen `count` times.
fn new_was_breached(count: u64) -> client::HttpFake {
    client::fake().with(
        "api.pwnedpasswords.com/range/*",
        format!("0018A45C4D1DEF81644B54AB7F969B88D65:0\r\n{NEW_SHA1_SUFFIX}:{count}\r\n"),
    )
}

/// Ask for a reset link for `email` and return the response.
async fn ask(app: &Application, email: &str) -> TestResponse {
    app.post("/forgot-password")
        .from("/forgot-password")
        .form([("email", email)])
        .await
}

/// The token of the last reset email queued.
fn last_token(mail: &mail::MailFake) -> String {
    let emails = mail.queued::<ResetPasswordEmail>();
    emails
        .last()
        .expect("a reset email")
        .mailable()
        .token
        .clone()
}

async fn reset(app: &Application, email: &str, token: &str, password: &str) -> TestResponse {
    app.post("/reset-password")
        .from(&format!("/reset-password/{token}?email={email}"))
        .form([
            ("token", token),
            ("email", email),
            ("password", password),
            ("password_confirmation", password),
        ])
        .await
}

/// Whether the password step accepts `password` for Alice.
async fn password_works(app: &Application, password: &str) -> bool {
    let response = app
        .post("/login")
        .from("/login")
        .form([("email", "alice@acme.test"), ("password", password)])
        .await;
    // Past the password step means on to a code step (or enrolment).
    response.status().is_redirection()
        && response
            .headers()
            .get("location")
            .and_then(|to| to.to_str().ok())
            .is_some_and(|to| to.ends_with("/login/mfa") || to.ends_with("/mfa/setup"))
}

#[laravel::test]
async fn a_reset_link_works_once(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let _breaches = no_breaches();
    alice().await?;

    ask(&app, "alice@acme.test").await.assert_redirect();
    mail.assert_queued_where::<ResetPasswordEmail>(|queued| queued.has_to("alice@acme.test"));
    let token = last_token(&mail);

    app.get(format!("/reset-password/{token}?email=alice@acme.test"))
        .await
        .assert_inertia()
        .component("auth/ResetPassword")
        .equals("usable", true);

    reset(&app, "alice@acme.test", &token, NEW)
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    assert!(password_works(&app, NEW).await, "the new password works");
    assert!(
        !password_works(&app, "correct horse battery").await,
        "the old password no longer works"
    );

    // The same link again: refused, and the page says so before any typing.
    reset(&app, "alice@acme.test", &token, SECOND)
        .await
        .assert_invalid_messages(&[("email", "invalid")]);
    app.get(format!("/reset-password/{token}?email=alice@acme.test"))
        .await
        .assert_inertia()
        .equals("usable", false);
    assert!(
        password_works(&app, NEW).await,
        "the refused reset changed nothing"
    );

    Ok(())
}

#[laravel::test]
async fn a_reset_link_expires_after_60_minutes(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let _breaches = no_breaches();
    alice().await?;

    ask(&app, "alice@acme.test").await;
    let token = last_token(&mail);

    app.travel(61.minutes());
    app.get(format!("/reset-password/{token}?email=alice@acme.test"))
        .await
        .assert_inertia()
        .equals("usable", false);
    reset(&app, "alice@acme.test", &token, NEW)
        .await
        .assert_invalid_messages(&[("email", "invalid")]);
    assert!(password_works(&app, "correct horse battery").await);

    // A link asked for now works: the refusal was the time, not the link.
    ask(&app, "alice@acme.test").await;
    let fresh = last_token(&mail);
    app.travel(59.minutes());
    reset(&app, "alice@acme.test", &fresh, NEW)
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn known_and_unknown_addresses_get_the_same_answer(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let _breaches = no_breaches();
    alice().await?;

    let known = ask(&app, "alice@acme.test").await;
    let unknown = ask(&app, "nobody@acme.test").await;
    for response in [&known, &unknown] {
        response.assert_redirect_to("/forgot-password");
        app.get("/forgot-password")
            .with_cookies_from(response)
            .await
            .assert_inertia()
            .flash("status", LINK_SENT);
    }
    // Only the real account got an email.
    mail.assert_queued_times::<ResetPasswordEmail>(1);

    // A made-up token reads the same for a known and an unknown address.
    for email in ["alice@acme.test", "nobody@acme.test"] {
        app.get(format!("/reset-password/made-up?email={email}"))
            .await
            .assert_inertia()
            .equals("usable", false);
        reset(&app, email, "made-up", NEW)
            .await
            .assert_invalid_messages(&[("email", "This password reset token is invalid.")]);
    }

    // The password step too: a wrong password and an unknown address read alike.
    for email in ["alice@acme.test", "nobody@acme.test"] {
        app.post("/login")
            .from("/login")
            .form([("email", email), ("password", "not the password")])
            .await
            .assert_invalid_messages(&[("email", "These credentials do not match our records.")]);
    }

    Ok(())
}

#[laravel::test]
async fn a_new_password_must_be_long_uncommon_and_unbreached(
    app: Application,
) -> laravel::Result<()> {
    let mail = mail::fake();
    alice().await?;
    ask(&app, "alice@acme.test").await;
    let token = last_token(&mail);

    let refusals = [
        ("short pass", "at least 12"),
        (COMMON, "too common"),
        ("alice-in-acme-2026", "email address"),
        ("my recordant login", "the name Recordant"),
    ];
    {
        let _breaches = no_breaches();
        for (password, reason) in refusals {
            reset(&app, "alice@acme.test", &token, password)
                .await
                .assert_invalid_messages(&[("password", reason)]);
        }

        app.post("/reset-password")
            .from("/forgot-password")
            .form([
                ("token", token.as_str()),
                ("email", "alice@acme.test"),
                ("password", NEW),
                ("password_confirmation", "something else entirely"),
            ])
            .await
            .assert_invalid(&["password"]);
    }

    {
        let breach = new_was_breached(7);
        reset(&app, "alice@acme.test", &token, NEW)
            .await
            .assert_invalid_messages(&[("password", "data breach")]);
        // Only the first five characters of the hash leave, padded.
        breach.assert_sent_count(1).assert_sent(|request| {
            request
                .url()
                .ends_with(&format!("/range/{NEW_SHA1_PREFIX}"))
                && request.header("add-padding") == Some("true")
                && !request.url().contains(NEW_SHA1_SUFFIX)
        });
    }

    // None of the refusals used up the link.
    let _breaches = no_breaches();
    reset(&app, "alice@acme.test", &token, NEW)
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn a_breach_service_outage_does_not_block_a_reset(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let _down = client::fake().with("api.pwnedpasswords.com/range/*", 503);
    alice().await?;
    ask(&app, "alice@acme.test").await;
    let token = last_token(&mail);

    // The other rules still apply while the service is down.
    reset(&app, "alice@acme.test", &token, COMMON)
        .await
        .assert_invalid_messages(&[("password", "too common")]);
    reset(&app, "alice@acme.test", &token, NEW)
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn a_reset_signs_out_every_session(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let _breaches = no_breaches();
    let alice = alice().await?;
    let company = fixtures::company("Acme", "acme").await?;
    fixtures::member(company, alice.id, "Staff").await?;

    let signed_in = fixtures::sign_in(&app, &alice, "correct horse battery").await?;
    app.get("/inbox")
        .with_cookies_from(&signed_in)
        .await
        .assert_ok();

    ask(&app, "alice@acme.test").await;
    reset(&app, "alice@acme.test", &last_token(&mail), NEW)
        .await
        .assert_redirect_to("/login");

    app.get("/inbox")
        .with_cookies_from(&signed_in)
        .await
        .assert_redirect_to("/login");

    Ok(())
}
