//! W1.7: how long a session lasts (D-058, D-141). The standard 60-minute idle
//! limit is in `auth.rs` and `time.rs`; these tests cover the 12 hours from
//! sign-in and a company's shorter idle time.

use app::models::User;
use app::sessions;
use app::testing::{fixtures, look_alike};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;

async fn find(email: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("no such user"))
}

/// Shorten `company`'s idle time, as its admins do on the Company settings page (W7.1).
async fn set_idle_minutes(company: Ulid, minutes: i16) -> laravel::Result<()> {
    db::query!("UPDATE companies SET idle_minutes = {minutes} WHERE id = {company}")
        .update()
        .await?;
    Ok(())
}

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

/// A session signed in some other way than the sign-in form has no start
/// time. It must still end: its twelve hours start at its first request.
/// (`acting_as` signs in one request at a time, so each request repeats it;
/// the session cookie carries the start time.)
#[laravel::test]
async fn a_session_with_no_start_time_ends_12_hours_after_its_first_request(
    app: Application,
) -> laravel::Result<()> {
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;
    let mut last = app.get("/console").acting_as(&sam).await;
    last.assert_ok();

    // Busy for 11 hours 40 minutes: still in.
    for _ in 0..14 {
        app.travel(50.minutes());
        last = app
            .get("/console")
            .acting_as(&sam)
            .with_cookies_from(&last)
            .await;
        last.assert_ok();
    }
    // Twenty-one minutes later the twelve hours from the first request are up.
    app.travel(21.minutes());
    let ended = app
        .get("/console")
        .acting_as(&sam)
        .with_cookies_from(&last)
        .await;
    ended.assert_redirect_to("/login");
    app.get("/login")
        .with_cookies_from(&ended)
        .await
        .assert_inertia()
        .flash("status", sessions::ENDED);

    Ok(())
}

#[laravel::test]
async fn a_companys_shorter_idle_time_signs_its_people_out(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    set_idle_minutes(pair.b.company, 15).await?;
    let colleague = find(pair.b.colleague_email).await?;
    // Time stands still from here: a second that passed between the sign-in
    // and the first step would make fifteen minutes one second too long.
    app.freeze_time();
    let mut last = fixtures::sign_in(&app, &colleague, fixtures::PASSWORD).await?;

    // Each page within 15 minutes, to the second, keeps the session going.
    for _ in 0..3 {
        app.travel(15.minutes());
        last = app.get("/inbox").with_cookies_from(&last).await;
        last.assert_ok();
    }

    // Sixteen minutes without a page: signed out, and told why.
    app.travel(16.minutes());
    let ended = app.get("/inbox").with_cookies_from(&last).await;
    ended.assert_redirect_to("/login").assert_guest();
    app.get("/login")
        .with_cookies_from(&ended)
        .await
        .assert_inertia()
        .flash(
            "status",
            "You were signed out after 15 minutes without activity. Sign in again to continue.",
        );

    Ok(())
}

#[laravel::test]
async fn the_idle_time_is_that_of_the_company_being_worked_in(
    app: Application,
) -> laravel::Result<()> {
    // Only the second company shortens it. The person who works for both is
    // working in the first, so she keeps the standard 60 minutes; so does
    // our staff, who belong to no company.
    let pair = look_alike::create().await?;
    set_idle_minutes(pair.b.company, 15).await?;
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;
    let both = fixtures::sign_in(&app, &pair.both, fixtures::PASSWORD).await?;
    let staff = fixtures::sign_in(&app, &sam, fixtures::PASSWORD).await?;

    app.travel(40.minutes());
    app.get("/inbox")
        .with_cookies_from(&both)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("company", pair.a.name);
    app.get("/console")
        .with_cookies_from(&staff)
        .await
        .assert_ok();

    Ok(())
}

/// After the standard 60 minutes the session itself is gone, so what the
/// browser keeps says why. Nobody who signed out, or never signed in, is told.
#[laravel::test]
async fn someone_who_was_away_for_an_hour_is_told_why(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let ana = find(pair.a.colleague_email).await?;
    app.freeze_time();
    let signed_in = fixtures::sign_in(&app, &ana, fixtures::PASSWORD).await?;
    let last = app.get("/inbox").with_cookies_from(&signed_in).await;
    last.assert_ok();
    let told = async |after: &laravel::testing::TestResponse| {
        let page = app.get("/login").with_cookies_from(after).await;
        page.assert_ok();
        json!(page.assert_inertia().page())["flash"]["left_alone"].clone()
    };

    // After 60 minutes to the second nothing is said yet; a second later it is.
    app.travel(60.minutes());
    let only = last.cookie("left_alone").expect("kept in the browser");
    let page = app.get("/login").cookie("left_alone", only).await;
    let flash = json!(page.assert_ok().assert_inertia().page())["flash"].clone();
    assert_eq!(flash["left_alone"], json!(null));
    app.travel(1.seconds());
    let gone = app.get("/inbox").with_cookies_from(&last).await;
    gone.assert_redirect_to("/login").assert_guest();
    assert_eq!(told(&last).await, json!(sessions::idle_message(60)));

    // Not the next day, when it says nothing any more.
    app.travel(12.hours());
    assert_eq!(told(&last).await, json!(null));

    // Nor someone who signed out.
    let signed_in = fixtures::sign_in(&app, &ana, fixtures::PASSWORD).await?;
    let last = app.get("/inbox").with_cookies_from(&signed_in).await;
    let out = app.post("/logout").with_cookies_from(&last).await;
    out.assert_redirect().assert_cookie_expired("left_alone");
    // Nor someone made to by a company's shorter time, who is told that.
    set_idle_minutes(pair.a.company, 15).await?;
    let signed_in = fixtures::sign_in(&app, &ana, fixtures::PASSWORD).await?;
    let last = app.get("/inbox").with_cookies_from(&signed_in).await;
    app.travel(16.minutes());
    let ended = app.get("/inbox").with_cookies_from(&last).await;
    ended
        .assert_redirect_to("/login")
        .assert_cookie_expired("left_alone");
    // Away for longer than the hour, they are told of the shorter time.
    app.travel(61.minutes());
    assert_eq!(told(&last).await, json!(sessions::idle_message(15)));
    Ok(())
}
