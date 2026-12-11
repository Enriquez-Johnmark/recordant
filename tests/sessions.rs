//! W1.7: how long a session lasts (D-058). The 60-minute idle limit is in
//! `auth.rs` and `time.rs`; these tests cover the 12 hours from sign-in.

use app::sessions;
use app::testing::fixtures;
use laravel::testing::prelude::*;

#[laravel::test]
async fn a_busy_session_ends_12_hours_after_sign_in(app: Application) -> laravel::Result<()> {
    let alice = fixtures::user("Alice", "alice@acme.test").await?;
    let company = fixtures::company("Acme", "acme").await?;
    fixtures::member(company, alice.id, "Staff").await?;
    let mut last = fixtures::sign_in(&app, &alice, fixtures::PASSWORD).await?;

    // Busy all day: a page every 50 minutes keeps the idle limit away.
    for _ in 0..14 {
        app.travel(50.minutes());
        last = app.get("/inbox").with_cookies_from(&last).await;
        last.assert_ok();
    }
    // 11 hours 59 minutes after sign-in: still in.
    app.travel(19.minutes());
    let busy = app.get("/inbox").with_cookies_from(&last).await;
    busy.assert_ok();

    // Two minutes later the twelve hours are up, however busy.
    app.travel(2.minutes());
    let ended = app.get("/inbox").with_cookies_from(&busy).await;
    ended.assert_redirect_to("/login").assert_guest();
    app.get("/login")
        .with_cookies_from(&ended)
        .await
        .assert_inertia()
        .flash("status", sessions::ENDED);

    // The old session cookie no longer opens anything either.
    app.get("/inbox")
        .with_cookies_from(&busy)
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn staff_sessions_end_after_12_hours_too(app: Application) -> laravel::Result<()> {
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;
    let mut last = fixtures::sign_in(&app, &sam, fixtures::PASSWORD).await?;
    last.assert_redirect_to("/console");

    for _ in 0..15 {
        app.travel(50.minutes());
        last = app.get("/console").with_cookies_from(&last).await;
        if !last.status().is_success() {
            break;
        }
    }
    // 12.5 hours after sign-in, in a session never idle for an hour.
    last.assert_redirect_to("/login").assert_guest();

    Ok(())
}
