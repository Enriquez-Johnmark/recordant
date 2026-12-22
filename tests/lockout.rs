//! W1.3: lockout and slow-down. Ten failures within 15 minutes lock an
//! address for 15 minutes from every IP address; one IP address gets 100
//! failures an hour across all addresses; an unknown address reads the same.

use app::lockout::LOCKED;
use app::mfa;
use app::models::User;
use app::testing::fixtures;
use laravel::auth::ResetPasswordEmail;
use laravel::db;
use laravel::http::client;
use laravel::mail;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

const WRONG: &str = "not the password";

/// A password attempt for `email` from the IP address 203.0.113.`host`.
async fn attempt(app: &Application, email: &str, password: &str, host: u8) -> TestResponse {
    app.post("/login")
        .from("/login")
        .with_ip([203, 0, 113, host])
        .form([("email", email), ("password", password)])
        .await
}

/// Ten wrong passwords for `email`, each from its own IP address, so only
/// the per-address count adds up.
async fn ten_failures(app: &Application, email: &str) {
    for host in 1..=10 {
        attempt(app, email, WRONG, host)
            .await
            .assert_invalid_messages(&[("email", "do not match")]);
    }
}

#[laravel::test]
async fn ten_failures_lock_the_address_for_15_minutes_from_everywhere(
    app: Application,
) -> laravel::Result<()> {
    fixtures::user("Alice", "alice@acme.test").await?;

    // Nine failures do not lock.
    for host in 1..=9 {
        attempt(&app, "alice@acme.test", WRONG, host).await;
    }
    attempt(&app, "alice@acme.test", fixtures::PASSWORD, 50)
        .await
        .assert_redirect_to("/mfa/setup");

    // Signing in all the way would forget them; the password step alone
    // does not, so the tenth failure locks.
    attempt(&app, "alice@acme.test", WRONG, 10).await;

    // Locked: even the right password, from a new IP address, is refused.
    attempt(&app, "alice@acme.test", fixtures::PASSWORD, 99)
        .await
        .assert_invalid_messages(&[("email", LOCKED)]);

    app.travel(14.minutes());
    attempt(&app, "alice@acme.test", fixtures::PASSWORD, 99)
        .await
        .assert_invalid_messages(&[("email", LOCKED)]);

    app.travel(2.minutes());
    attempt(&app, "alice@acme.test", fixtures::PASSWORD, 99)
        .await
        .assert_redirect_to("/mfa/setup");

    Ok(())
}

/// Whoever fails is the one who waits: nine for Alice and nine for Bob lock
/// neither.
#[laravel::test]
async fn each_address_has_a_count_of_its_own(app: Application) -> laravel::Result<()> {
    fixtures::user("Alice", "alice@acme.test").await?;
    fixtures::user("Bob", "bob@acme.test").await?;
    for host in 1..=9 {
        attempt(&app, "alice@acme.test", WRONG, host).await;
        attempt(&app, "bob@acme.test", WRONG, host + 100).await;
    }
    for (host, email) in [(50, "alice@acme.test"), (51, "bob@acme.test")] {
        attempt(&app, email, fixtures::PASSWORD, host)
            .await
            .assert_redirect_to("/mfa/setup");
    }
    Ok(())
}

#[laravel::test]
async fn an_unknown_address_locks_and_reads_the_same(app: Application) -> laravel::Result<()> {
    fixtures::user("Alice", "alice@acme.test").await?;

    ten_failures(&app, "alice@acme.test").await;
    ten_failures(&app, "nobody@acme.test").await;

    let known = attempt(&app, "alice@acme.test", WRONG, 99).await;
    let unknown = attempt(&app, "nobody@acme.test", WRONG, 99).await;
    for response in [&known, &unknown] {
        response.assert_invalid_messages(&[("email", LOCKED)]);
    }
    assert_eq!(known.status(), unknown.status());

    // The address is the key, whatever its letter case.
    attempt(&app, "ALICE@acme.test", fixtures::PASSWORD, 99)
        .await
        .assert_invalid_messages(&[("email", LOCKED)]);

    Ok(())
}

#[laravel::test]
async fn wrong_codes_count_toward_the_lock(app: Application) -> laravel::Result<()> {
    let alice = fixtures::user("Alice", "alice@acme.test").await?;
    let secret = mfa::new_secret();
    let encrypted = mfa::encrypt(&secret)?;
    db::query!(
        "UPDATE users SET mfa_secret = {encrypted}, mfa_confirmed_at = now() WHERE id = {alice.id}"
    )
    .update()
    .await?;

    // Someone who has the password tries codes: five a minute at most, and
    // after ten in all the address is locked.
    let mut open = None;
    for round in 0..2 {
        let password = attempt(&app, "alice@acme.test", fixtures::PASSWORD, 1).await;
        password.assert_redirect_to("/login/mfa");
        for _ in 0..5 {
            app.post("/login/mfa")
                .from("/login/mfa")
                .with_cookies_from(&password)
                .form([("code", "000000")])
                .await
                .assert_invalid(&["code"]);
        }
        if round == 0 {
            app.travel(1.minutes());
        }
        open = Some(password);
    }

    attempt(&app, "alice@acme.test", fixtures::PASSWORD, 1)
        .await
        .assert_invalid_messages(&[("email", LOCKED)]);

    // A code step already open is closed by the lock, even with a right code.
    let code = mfa::code_at(&secret, mfa::now())?;
    app.post("/login/mfa")
        .from("/login/mfa")
        .with_cookies_from(open.as_ref().expect("a code step"))
        .form([("code", code.as_str())])
        .await
        .assert_invalid_messages(&[("code", LOCKED)])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn a_password_reset_lifts_the_lock(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let _breaches = client::fake().with("api.pwnedpasswords.com/range/*", "");
    fixtures::user("Alice", "alice@acme.test").await?;

    ten_failures(&app, "alice@acme.test").await;
    attempt(&app, "alice@acme.test", fixtures::PASSWORD, 99)
        .await
        .assert_invalid_messages(&[("email", LOCKED)]);

    app.post("/forgot-password")
        .form([("email", "alice@acme.test")])
        .await;
    let token = mail.queued::<ResetPasswordEmail>()[0]
        .mailable()
        .token
        .clone();
    let new = "violet tractor sings quietly";
    app.post("/reset-password")
        .form([
            ("token", token.as_str()),
            ("email", "alice@acme.test"),
            ("password", new),
            ("password_confirmation", new),
        ])
        .await
        .assert_redirect_to("/login");

    attempt(&app, "alice@acme.test", new, 99)
        .await
        .assert_redirect_to("/mfa/setup");

    Ok(())
}

#[laravel::test]
async fn one_ip_address_gets_100_failures_an_hour(app: Application) -> laravel::Result<()> {
    // A different address each time, so neither the per-address count nor
    // the per-client slow-down is what stops it.
    for n in 0..100 {
        attempt(&app, &format!("guess{n}@acme.test"), WRONG, 7)
            .await
            .assert_invalid(&["email"]);
    }
    attempt(&app, "guess100@acme.test", WRONG, 7)
        .await
        .assert_status(429);

    // Another IP address is not held back.
    attempt(&app, "guess100@acme.test", WRONG, 8)
        .await
        .assert_invalid(&["email"]);

    Ok(())
}

/// The slow-down keeps working for real accounts (it is per address and
/// IP address, 5 a minute).
#[laravel::test]
async fn one_client_is_slowed_after_five_failures(app: Application) -> laravel::Result<()> {
    let alice: User = fixtures::user("Alice", "alice@acme.test").await?;
    assert!(alice.email_verified_at.is_some());

    for _ in 0..5 {
        attempt(&app, "alice@acme.test", WRONG, 1)
            .await
            .assert_invalid(&["email"]);
    }
    attempt(&app, "alice@acme.test", fixtures::PASSWORD, 1)
        .await
        .assert_status(429);
    app.travel(1.minutes());
    attempt(&app, "alice@acme.test", fixtures::PASSWORD, 1)
        .await
        .assert_redirect_to("/mfa/setup");

    Ok(())
}

/// The right password starts that client's five afresh; signing in all the
/// way also forgets the address's failures, so old slips never add up to a
/// lock.
#[laravel::test]
async fn getting_in_forgets_the_slips_before_it(app: Application) -> laravel::Result<()> {
    let alice: User = fixtures::user("Alice", "alice@acme.test").await?;

    for _ in 0..2 {
        for _ in 0..4 {
            attempt(&app, "alice@acme.test", WRONG, 1)
                .await
                .assert_invalid(&["email"]);
        }
        attempt(&app, "alice@acme.test", fixtures::PASSWORD, 1)
            .await
            .assert_redirect_to("/mfa/setup");
    }

    // Eight of the ten that lock. In all the way, and two more do not.
    fixtures::sign_in(&app, &alice, fixtures::PASSWORD).await?;
    for host in 11..=12 {
        attempt(&app, "alice@acme.test", WRONG, host).await;
    }
    attempt(&app, "alice@acme.test", fixtures::PASSWORD, 50)
        .await
        .assert_redirect_to("/login/mfa");
    Ok(())
}
