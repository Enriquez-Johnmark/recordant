//! W1.9 (F1.11, D-143): password re-entry. A dangerous action needs the
//! password typed within the last ten minutes, counted from the re-entry and
//! not extended by activity. Signing in and the Account page's password
//! checks start the ten minutes too. Wrong re-entries count toward the
//! sign-in lockout, and the try that locks the address signs the session
//! out. Role changes take a proof that only a re-entry gives; that is checked
//! by the compiler (and the `compile_fail` example in `src/reentry.rs`).

use app::lockout::LOCKED;
use app::reentry::{NEEDED, WRONG_PASSWORD};
use app::testing::{fixtures, look_alike};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

const WRONG: &str = "not my password at all";

async fn status(company: Ulid) -> laravel::Result<Option<String>> {
    db::query!("SELECT status FROM companies WHERE id = {company}")
        .scalar()
        .await
}

/// Suspend `company` from the console page, as the signed-in `device`.
async fn suspend(app: &Application, device: &TestResponse, company: Ulid) -> TestResponse {
    app.post(format!("/console/companies/{company}/suspend"))
        .with_cookies_from(device)
        .from("/console")
        .await
}

async fn reactivate(app: &Application, device: &TestResponse, company: Ulid) {
    app.post(format!("/console/companies/{company}/reactivate"))
        .with_cookies_from(device)
        .from("/console")
        .await
        .assert_redirect_to("/console");
}

/// Type `password` into the re-entry dialog on `page`.
async fn reenter(
    app: &Application,
    device: &TestResponse,
    page: &str,
    password: &str,
) -> TestResponse {
    app.post("/confirm-password")
        .with_cookies_from(device)
        .from(page)
        .form([("current_password", password)])
        .await
}

#[laravel::test]
async fn suspending_a_company_needs_the_password_typed_in_the_last_ten_minutes(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;
    let device = fixtures::sign_in(&app, &sam, fixtures::PASSWORD).await?;

    // Eleven minutes after sign-in: refused, and the page is told to ask.
    app.travel(11.minutes());
    suspend(&app, &device, a)
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    assert_eq!(status(a).await?.as_deref(), Some("active"));

    // A wrong password does not open it.
    reenter(&app, &device, "/console", WRONG)
        .await
        .assert_invalid_messages(&[("current_password", WRONG_PASSWORD)]);
    suspend(&app, &device, a).await.assert_invalid(&["reentry"]);

    // The right one sends the person back to the page, and the action works.
    reenter(&app, &device, "/console", fixtures::PASSWORD)
        .await
        .assert_redirect_to("/console");
    suspend(&app, &device, a)
        .await
        .assert_redirect_to("/console");
    assert_eq!(status(a).await?.as_deref(), Some("suspended"));

    // Nine minutes later it still works. Reactivating never needs it.
    app.travel(9.minutes());
    reactivate(&app, &device, a).await;
    suspend(&app, &device, a)
        .await
        .assert_redirect_to("/console");
    // A refusal goes back to the same page: only the status tells them apart.
    assert_eq!(status(a).await?.as_deref(), Some("suspended"));
    reactivate(&app, &device, a).await;

    // Ten minutes after the re-entry it is over, busy as the minute before was.
    app.travel(1.minutes());
    suspend(&app, &device, a)
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    assert_eq!(status(a).await?.as_deref(), Some("active"));

    Ok(())
}

#[laravel::test]
async fn signing_in_and_the_account_pages_password_checks_start_the_ten_minutes(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let a = pair.a.company;
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;
    let device = fixtures::sign_in(&app, &sam, fixtures::PASSWORD).await?;

    // Right after sign-in, no second password is asked for.
    suspend(&app, &device, a)
        .await
        .assert_redirect_to("/console");
    reactivate(&app, &device, a).await;

    // "Sign out other devices" checks the password: the ten minutes start.
    app.travel(11.minutes());
    suspend(&app, &device, a).await.assert_invalid(&["reentry"]);
    // The password checks give this device a fresh session cookie.
    let device = app
        .post("/account/devices/sign-out")
        .with_cookies_from(&device)
        .from("/account")
        .form([("current_password", fixtures::PASSWORD)])
        .await;
    device.assert_redirect_to("/account");
    suspend(&app, &device, a)
        .await
        .assert_redirect_to("/console");
    reactivate(&app, &device, a).await;

    // So does changing the password.
    app.travel(11.minutes());
    suspend(&app, &device, a).await.assert_invalid(&["reentry"]);
    let new_password = "quiet lanterns over pasig";
    let device = app
        .post("/account/password")
        .with_cookies_from(&device)
        .from("/account")
        .form([
            ("current_password", fixtures::PASSWORD),
            ("password", new_password),
            ("password_confirmation", new_password),
        ])
        .await;
    device.assert_redirect_to("/account");
    suspend(&app, &device, a)
        .await
        .assert_redirect_to("/console");

    Ok(())
}

#[laravel::test]
async fn wrong_reentries_lock_the_address_and_sign_the_session_out(
    app: Application,
) -> laravel::Result<()> {
    let alice = fixtures::user("Alice", "alice@acme.test").await?;
    let device = fixtures::sign_in(&app, &alice, fixtures::PASSWORD).await?;

    // Nine failures, five a minute so the per-client slow-down allows them.
    for tries in [5, 4] {
        for _ in 0..tries {
            reenter(&app, &device, "/account", WRONG)
                .await
                .assert_invalid_messages(&[("current_password", WRONG_PASSWORD)]);
        }
        app.travel(61.seconds());
    }

    // The tenth locks the address and ends this session, and says why.
    let locked = reenter(&app, &device, "/account", WRONG).await;
    locked.assert_redirect_to("/login").assert_guest();
    app.get("/login")
        .with_cookies_from(&locked)
        .await
        .assert_inertia()
        .flash("status", LOCKED);
    app.get("/account")
        .with_cookies_from(&device)
        .await
        .assert_redirect_to("/login");

    // Signing in again is locked too, even with the right password.
    app.post("/login")
        .form([
            ("email", alice.email.as_str()),
            ("password", fixtures::PASSWORD),
        ])
        .await
        .assert_invalid_messages(&[("email", LOCKED)]);

    Ok(())
}

#[laravel::test]
async fn an_address_locked_from_the_sign_in_page_is_told_so_and_stays_signed_in(
    app: Application,
) -> laravel::Result<()> {
    let alice = fixtures::user("Alice", "alice@acme.test").await?;
    let device = fixtures::sign_in(&app, &alice, fixtures::PASSWORD).await?;

    // Someone else locks Alice's address from the sign-in page.
    for host in 1..=10 {
        app.post("/login")
            .from("/login")
            .with_ip([203, 0, 113, host])
            .form([("email", alice.email.as_str()), ("password", WRONG)])
            .await
            .assert_invalid(&["email"]);
    }

    // Her re-entry is refused with the reason, even with the right password,
    // but her session is not ended: she did nothing wrong.
    reenter(&app, &device, "/account", fixtures::PASSWORD)
        .await
        .assert_invalid_messages(&[("current_password", LOCKED)]);
    app.get("/account")
        .with_cookies_from(&device)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn guests_are_sent_to_sign_in(app: Application) -> laravel::Result<()> {
    app.post("/confirm-password")
        .form([("current_password", fixtures::PASSWORD)])
        .await
        .assert_redirect_to("/login");

    Ok(())
}
