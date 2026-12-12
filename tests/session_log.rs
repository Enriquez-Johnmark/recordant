//! W1.10 (D-148): how sessions end, in our Security log. Twelve hours, a
//! company's idle time, "sign out other devices" and a re-entry lock each
//! leave a row naming the person and the reason. A sign-out still signs out
//! when its row cannot be written; signing out other devices answers an
//! error then, though they are signed out (D-148).

mod support;

use app::models::User;
use app::testing::{fixtures, look_alike};
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use support::security::rows;

const WRONG: &str = "not the password";

/// The log's rows other than sign-in's, as (event, person, reason).
async fn session_rows() -> laravel::Result<Vec<(String, Option<i64>, Option<String>)>> {
    Ok(rows()
        .await?
        .into_iter()
        .filter(|row| !row.event.starts_with("sign_in."))
        .map(|row| (row.event, row.actor, row.reason))
        .collect())
}

fn row(event: &str, user: &User, reason: Option<&str>) -> (String, Option<i64>, Option<String>) {
    (event.to_owned(), Some(user.id), reason.map(str::to_owned))
}

async fn reenter(app: &Application, device: &TestResponse, password: &str) -> TestResponse {
    app.post("/confirm-password")
        .from("/account")
        .with_cookies_from(device)
        .form([("current_password", password)])
        .await
}

#[laravel::test]
async fn twelve_hours_end_a_session_and_are_logged(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let mut last = fixtures::sign_in(&app, &pair.both, fixtures::PASSWORD).await?;

    // A page every 50 minutes keeps the idle limit away.
    for _ in 0..14 {
        app.travel(50.minutes());
        last = app.get("/inbox").with_cookies_from(&last).await;
        last.assert_ok();
    }
    assert_eq!(session_rows().await?, []);

    app.travel(50.minutes());
    app.get("/inbox")
        .with_cookies_from(&last)
        .await
        .assert_redirect_to("/login")
        .assert_guest();

    assert_eq!(
        session_rows().await?,
        [row("session.ended", &pair.both, Some("twelve_hours"))]
    );
    Ok(())
}

#[laravel::test]
async fn a_companys_idle_time_ends_a_session_and_is_logged(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    db::query!("UPDATE companies SET idle_minutes = 15 WHERE id = {pair.b.company}")
        .update()
        .await?;
    let colleague = User::with_email(pair.b.colleague_email)
        .await?
        .ok_or_else(|| laravel::Error::msg("no colleague"))?;
    let other = User::with_email(pair.a.colleague_email)
        .await?
        .ok_or_else(|| laravel::Error::msg("no colleague"))?;
    let device = fixtures::sign_in(&app, &colleague, fixtures::PASSWORD).await?;
    let others = fixtures::sign_in(&app, &other, fixtures::PASSWORD).await?;

    // Sixteen minutes: company B's idle time is up, company A's is not.
    app.travel(16.minutes());
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_redirect_to("/login");
    app.get("/inbox")
        .with_cookies_from(&others)
        .await
        .assert_ok();

    assert_eq!(
        session_rows().await?,
        [row("session.ended", &colleague, Some("idle"))]
    );
    Ok(())
}

#[laravel::test]
async fn signing_out_other_devices_is_logged(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let device = fixtures::sign_in(&app, &pair.both, fixtures::PASSWORD).await?;

    app.post("/account/devices/sign-out")
        .from("/account")
        .with_cookies_from(&device)
        .form([("current_password", fixtures::PASSWORD)])
        .await
        .assert_redirect_to("/account");

    assert_eq!(
        session_rows().await?,
        [row("session.others_signed_out", &pair.both, None)]
    );
    Ok(())
}

/// Signing out other devices goes ahead, since it may be the person's
/// answer to a stolen session, but without its row it answers an error.
#[laravel::test]
async fn signing_out_other_devices_without_its_row_answers_an_error(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let laptop = fixtures::sign_in(&app, &pair.both, fixtures::PASSWORD).await?;
    let phone = fixtures::sign_in(&app, &pair.both, fixtures::PASSWORD).await?;
    db::query!(
        "ALTER TABLE security_log
         ADD CONSTRAINT no_sign_outs CHECK (event <> 'session.others_signed_out') NOT VALID"
    )
    .statement()
    .await?;

    let refused = app
        .post("/account/devices/sign-out")
        .from("/account")
        .with_cookies_from(&laptop)
        .form([("current_password", fixtures::PASSWORD)])
        .await;
    assert!(refused.status().is_server_error(), "{}", refused.status());
    app.get("/inbox")
        .with_cookies_from(&phone)
        .await
        .assert_redirect_to("/login");
    Ok(())
}

#[laravel::test]
async fn a_reentry_lock_and_its_sign_out_are_logged(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let device = fixtures::sign_in(&app, &pair.both, fixtures::PASSWORD).await?;

    // Five a minute, so the per-client slow-down allows them; the tenth
    // locks the address and ends the session.
    for tries in [5, 4] {
        for _ in 0..tries {
            reenter(&app, &device, WRONG)
                .await
                .assert_invalid(&["current_password"]);
        }
        app.travel(61.seconds());
    }
    assert_eq!(session_rows().await?, []);
    reenter(&app, &device, WRONG)
        .await
        .assert_redirect_to("/login")
        .assert_guest();

    let mut stored = session_rows().await?;
    stored.sort();
    assert_eq!(
        stored,
        [
            row("reentry.locked", &pair.both, Some("locked")),
            row("session.ended", &pair.both, Some("locked")),
        ]
    );
    Ok(())
}

/// A sign-out whose row cannot be written still signs out.
#[laravel::test]
async fn a_sign_out_stands_without_its_row(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let device = fixtures::sign_in(&app, &pair.both, fixtures::PASSWORD).await?;
    db::query!(
        "ALTER TABLE security_log
         ADD CONSTRAINT no_sign_outs CHECK (event <> 'session.ended') NOT VALID"
    )
    .statement()
    .await?;

    let out = app.post("/logout").with_cookies_from(&device).await;
    out.assert_redirect().assert_guest();
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_redirect_to("/login");
    Ok(())
}
