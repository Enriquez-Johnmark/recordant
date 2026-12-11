//! W1.7, D-141: the Account page. A person sees their signed-in devices and
//! can sign out the others, or change their password, which signs out the
//! others too. Both ask for the current password, and wrong ones count
//! toward the sign-in lockout.

use app::lockout;
use app::models::User;
use app::reentry::WRONG_PASSWORD;
use app::sessions::describe_device;
use app::testing::fixtures::{self, PASSWORD};
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

const NEW_PASSWORD: &str = "quiet lanterns over pasig";
const FIREFOX_ON_WINDOWS: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0";
const SAFARI_ON_IPHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1";

/// Production keeps sessions in the database, which the devices list reads.
fn app_with_database_sessions() -> Application {
    app::testing::configure()
        .with_envs([("SESSION_DRIVER", "database")])
        .create()
}

/// Sign `user` in as a new device whose browser sends `user_agent`.
async fn sign_in_on(
    app: &Application,
    user: &User,
    user_agent: &str,
) -> laravel::Result<TestResponse> {
    let device = fixtures::sign_in(app, user, PASSWORD).await?;
    // The test client sends no user agent: give this device's row its own.
    db::query!(
        "UPDATE sessions SET user_agent = {user_agent}
         WHERE user_id = {user.id} AND user_agent IS NULL"
    )
    .update()
    .await?;
    Ok(device)
}

async fn sessions_of(user: &User) -> laravel::Result<i64> {
    let count: Option<i64> = db::query!("SELECT count(*) FROM sessions WHERE user_id = {user.id}")
        .scalar()
        .await?;
    Ok(count.unwrap_or_default())
}

/// Whether the password step accepts `password` for `user`.
async fn password_works(app: &Application, user: &User, password: &str) -> bool {
    let response = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", password)])
        .await;
    response
        .headers()
        .get("location")
        .and_then(|to| to.to_str().ok())
        .is_some_and(|to| to.ends_with("/login/mfa"))
}

fn change(new: &str) -> [(&'static str, String); 3] {
    [
        ("current_password", PASSWORD.to_owned()),
        ("password", new.to_owned()),
        ("password_confirmation", new.to_owned()),
    ]
}

#[laravel::test]
async fn guests_are_sent_to_sign_in(app: Application) {
    app.get("/account").await.assert_redirect_to("/login");
    app.post("/account/password")
        .form(change(NEW_PASSWORD))
        .await
        .assert_redirect_to("/login");
    app.post("/account/devices/sign-out")
        .form([("current_password", PASSWORD)])
        .await
        .assert_redirect_to("/login");
}

#[laravel::test(app = app_with_database_sessions)]
async fn the_page_lists_the_persons_own_devices_this_one_first(
    app: Application,
) -> laravel::Result<()> {
    let alice = fixtures::user("Alice", "alice@acme.test").await?;
    let bob = fixtures::user("Bob", "bob@acme.test").await?;
    sign_in_on(&app, &alice, SAFARI_ON_IPHONE).await?;
    let laptop = sign_in_on(&app, &alice, FIREFOX_ON_WINDOWS).await?;
    sign_in_on(&app, &bob, FIREFOX_ON_WINDOWS).await?;

    app.get("/account")
        .with_cookies_from(&laptop)
        .await
        .assert_ok()
        .assert_inertia()
        .component("account/Show")
        // Alice's two devices; Bob's is not hers to see.
        .has_count("devices", 2)
        .equals("devices.0.description", "Firefox on Windows")
        .equals("devices.0.this_device", true)
        .equals("devices.1.description", "Safari on iPhone")
        .equals("devices.1.this_device", false)
        // Session ids never reach the page.
        .missing("devices.0.id")
        .missing("devices.1.id");

    Ok(())
}

#[laravel::test(app = app_with_database_sessions)]
async fn a_device_idle_past_the_lifetime_is_not_listed(app: Application) -> laravel::Result<()> {
    let alice = fixtures::user("Alice", "alice@acme.test").await?;
    sign_in_on(&app, &alice, SAFARI_ON_IPHONE).await?;
    app.travel(61.minutes());
    let laptop = sign_in_on(&app, &alice, FIREFOX_ON_WINDOWS).await?;

    app.get("/account")
        .with_cookies_from(&laptop)
        .await
        .assert_inertia()
        .has_count("devices", 1)
        .equals("devices.0.this_device", true);

    Ok(())
}

#[laravel::test(app = app_with_database_sessions)]
async fn signing_out_other_devices_keeps_this_one(app: Application) -> laravel::Result<()> {
    let alice = fixtures::user("Alice", "alice@acme.test").await?;
    let phone = sign_in_on(&app, &alice, SAFARI_ON_IPHONE).await?;
    let laptop = sign_in_on(&app, &alice, FIREFOX_ON_WINDOWS).await?;
    assert_eq!(sessions_of(&alice).await?, 2);

    let done = app
        .post("/account/devices/sign-out")
        .with_cookies_from(&laptop)
        .form([("current_password", PASSWORD)])
        .await;
    done.assert_redirect_to("/account");
    app.get("/account")
        .with_cookies_from(&done)
        .await
        .assert_ok()
        .assert_inertia()
        .flash("status", "Your other devices are signed out.")
        .has_count("devices", 1);

    // The phone is signed out and its row is gone; the password still works.
    app.get("/account")
        .with_cookies_from(&phone)
        .await
        .assert_redirect_to("/login");
    assert_eq!(sessions_of(&alice).await?, 1);
    assert!(password_works(&app, &alice, PASSWORD).await);

    Ok(())
}

#[laravel::test(app = app_with_database_sessions)]
async fn changing_the_password_signs_out_every_other_device(
    app: Application,
) -> laravel::Result<()> {
    let alice = fixtures::user("Alice", "alice@acme.test").await?;
    let phone = sign_in_on(&app, &alice, SAFARI_ON_IPHONE).await?;
    let laptop = sign_in_on(&app, &alice, FIREFOX_ON_WINDOWS).await?;

    let done = app
        .post("/account/password")
        .with_cookies_from(&laptop)
        .form(change(NEW_PASSWORD))
        .await;
    done.assert_redirect_to("/account");
    app.get("/account")
        .with_cookies_from(&done)
        .await
        .assert_ok()
        .assert_inertia()
        .flash(
            "status",
            "Your password has been changed, and your other devices are signed out.",
        );

    app.get("/account")
        .with_cookies_from(&phone)
        .await
        .assert_redirect_to("/login");
    assert_eq!(sessions_of(&alice).await?, 1);
    assert!(password_works(&app, &alice, NEW_PASSWORD).await);
    assert!(!password_works(&app, &alice, PASSWORD).await);

    Ok(())
}

#[laravel::test]
async fn a_wrong_current_password_changes_nothing(app: Application) -> laravel::Result<()> {
    let alice = fixtures::user("Alice", "alice@acme.test").await?;
    let device = fixtures::sign_in(&app, &alice, PASSWORD).await?;

    app.post("/account/password")
        .with_cookies_from(&device)
        .from("/account")
        .form([
            ("current_password", "not my password at all"),
            ("password", NEW_PASSWORD),
            ("password_confirmation", NEW_PASSWORD),
        ])
        .await
        .assert_invalid_messages(&[("current_password", WRONG_PASSWORD)]);
    app.post("/account/devices/sign-out")
        .with_cookies_from(&device)
        .from("/account")
        .form([("current_password", "not my password at all")])
        .await
        .assert_invalid_messages(&[("current_password", WRONG_PASSWORD)]);

    assert!(password_works(&app, &alice, PASSWORD).await);
    assert!(!password_works(&app, &alice, NEW_PASSWORD).await);

    Ok(())
}

#[laravel::test]
async fn a_new_password_follows_the_reset_rules(app: Application) -> laravel::Result<()> {
    let alice = fixtures::user("Alice", "alice@acme.test").await?;
    let device = fixtures::sign_in(&app, &alice, PASSWORD).await?;

    for (new, reason) in [
        ("short", "at least 12"),
        ("password1234", "too common"),
        // The rule reads the signed-in person's own address, not a field.
        ("alice is my name 42", "email address"),
    ] {
        app.post("/account/password")
            .with_cookies_from(&device)
            .from("/account")
            .form(change(new))
            .await
            .assert_invalid_messages(&[("password", reason)]);
    }
    app.post("/account/password")
        .with_cookies_from(&device)
        .from("/account")
        .form([
            ("current_password", PASSWORD),
            ("password", NEW_PASSWORD),
            ("password_confirmation", "something else entirely"),
        ])
        .await
        .assert_invalid(&["password"]);

    assert!(password_works(&app, &alice, PASSWORD).await);

    Ok(())
}

#[laravel::test]
async fn wrong_current_passwords_lock_sign_in(app: Application) -> laravel::Result<()> {
    let alice = fixtures::user("Alice", "alice@acme.test").await?;
    let device = fixtures::sign_in(&app, &alice, PASSWORD).await?;
    let wrong = || [("current_password", "not my password at all")];

    // Nine failures, five a minute so the per-client slow-down allows them.
    for tries in [5, 4] {
        for _ in 0..tries {
            app.post("/account/devices/sign-out")
                .with_cookies_from(&device)
                .from("/account")
                .form(wrong())
                .await
                .assert_invalid_messages(&[("current_password", WRONG_PASSWORD)]);
        }
        app.travel(61.seconds());
    }

    // The tenth locks the address and signs this device out too (D-143):
    // ten wrong passwords in a signed-in session suggest someone else.
    let locked = app
        .post("/account/devices/sign-out")
        .with_cookies_from(&device)
        .from("/account")
        .form(wrong())
        .await;
    locked.assert_redirect_to("/login").assert_guest();
    app.get("/login")
        .with_cookies_from(&locked)
        .await
        .assert_inertia()
        .flash("status", lockout::LOCKED);
    app.get("/account")
        .with_cookies_from(&device)
        .await
        .assert_redirect_to("/login");

    // Sign-in is locked, even with the right password.
    app.post("/login")
        .form([("email", alice.email.as_str()), ("password", PASSWORD)])
        .await
        .assert_invalid_messages(&[("email", lockout::LOCKED)]);

    Ok(())
}

#[laravel::test]
async fn a_password_change_with_wrong_current_passwords_locks_too(
    app: Application,
) -> laravel::Result<()> {
    let alice = fixtures::user("Alice", "alice@acme.test").await?;
    let device = fixtures::sign_in(&app, &alice, PASSWORD).await?;
    let wrong = || {
        [
            ("current_password", "not my password at all"),
            ("password", NEW_PASSWORD),
            ("password_confirmation", NEW_PASSWORD),
        ]
    };

    for tries in [5, 4] {
        for _ in 0..tries {
            app.post("/account/password")
                .with_cookies_from(&device)
                .from("/account")
                .form(wrong())
                .await
                .assert_invalid_messages(&[("current_password", WRONG_PASSWORD)]);
        }
        app.travel(61.seconds());
    }

    // The tenth signs this device out, and the password stays as it was.
    app.post("/account/password")
        .with_cookies_from(&device)
        .from("/account")
        .form(wrong())
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    app.get("/account")
        .with_cookies_from(&device)
        .await
        .assert_redirect_to("/login");
    lockout::unlock(&alice.email).await?;
    assert!(password_works(&app, &alice, PASSWORD).await);

    Ok(())
}

#[laravel::test]
async fn staff_have_the_same_page(app: Application) -> laravel::Result<()> {
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;
    let device = fixtures::sign_in(&app, &sam, PASSWORD).await?;

    // Tests keep sessions in memory, so the page describes this request.
    app.get("/account")
        .with_cookies_from(&device)
        .header("user-agent", SAFARI_ON_IPHONE)
        .await
        .assert_ok()
        .assert_inertia()
        .component("account/Show")
        .has_count("devices", 1)
        .equals("devices.0.description", "Safari on iPhone")
        .equals("devices.0.this_device", true);

    Ok(())
}

#[test]
fn devices_are_described_as_people_know_them() {
    for (agent, described) in [
        (FIREFOX_ON_WINDOWS, "Firefox on Windows"),
        (SAFARI_ON_IPHONE, "Safari on iPhone"),
        (
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            "Chrome on macOS",
        ),
        (
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0",
            "Edge on Windows",
        ),
        (
            "Mozilla/5.0 (Linux; Android 14; SM-S918B) AppleWebKit/537.36 (KHTML, like Gecko) SamsungBrowser/26.0 Chrome/122.0.0.0 Mobile Safari/537.36",
            "Samsung Internet on Android",
        ),
        (
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 OPR/115.0.0.0",
            "Opera on Windows",
        ),
        (
            "Mozilla/5.0 (iPad; CPU OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/131.0 Mobile/15E148 Safari/604.1",
            "Chrome on iPad",
        ),
        (
            "Mozilla/5.0 (X11; CrOS x86_64 14541.0.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            "Chrome on ChromeOS",
        ),
        (
            "Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0",
            "Firefox on Linux",
        ),
        // A known browser on a system it does not name: just the browser.
        ("Mozilla/5.0 (Haiku) Firefox/133.0", "Firefox"),
        ("curl/8.5.0", "Unknown browser"),
        (
            "Mozilla/5.0 (Windows NT 10.0) SomeNewBrowser/1.0",
            "Unknown browser on Windows",
        ),
        ("", "Unknown browser"),
    ] {
        assert_eq!(describe_device(agent), described, "{agent}");
    }
}
