//! W1.10 (D-148): refused access in our Security log. A missing ability
//! (with the company and the ability), the staff console for someone who is
//! not staff, and a tab of another company are each a row naming the
//! person. Allowed requests write none. A refusal stands when its row
//! cannot be written.

mod support;

use app::invitations;
use app::models::User;
use app::testing::{fixtures, look_alike};
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::testing::prelude::*;
use support::security::rows;
use support::switching::working_in;

/// The log's refusals, as (person, company, reason).
async fn refusals() -> laravel::Result<Vec<(Option<i64>, Option<Ulid>, Option<String>)>> {
    let mut found: Vec<_> = rows()
        .await?
        .into_iter()
        .filter(|row| row.event == "access.refused")
        .map(|row| (row.actor, row.company, row.reason))
        .collect();
    found.sort();
    Ok(found)
}

async fn colleague(email: &str) -> laravel::Result<User> {
    User::with_email(email)
        .await?
        .ok_or_else(|| laravel::Error::msg("no colleague"))
}

#[laravel::test]
async fn a_missing_ability_is_refused_and_logged(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let jose_a = colleague(pair.a.colleague_email).await?;
    let jose_b = colleague(pair.b.colleague_email).await?;
    let device = fixtures::sign_in(&app, &jose_a, fixtures::PASSWORD).await?;
    let admins = fixtures::sign_in(&app, &pair.both, fixtures::PASSWORD).await?;

    // The People page is for admins: Jose of company A is refused, Maria,
    // an admin, is not.
    app.get("/people")
        .with_cookies_from(&device)
        .await
        .assert_status(403);
    app.get("/people")
        .with_cookies_from(&admins)
        .await
        .assert_ok();
    // A check inside a company's transaction is logged the same way.
    assert!(
        invitations::cancel(pair.b.company, jose_b.id, str::ulid())
            .await
            .is_err()
    );

    let mut expected = vec![
        (
            Some(jose_a.id),
            Some(pair.a.company),
            Some("ability:admin".to_owned()),
        ),
        (
            Some(jose_b.id),
            Some(pair.b.company),
            Some("ability:admin".to_owned()),
        ),
    ];
    expected.sort();
    assert_eq!(refusals().await?, expected);
    Ok(())
}

#[laravel::test]
async fn the_console_is_refused_to_others_and_logged(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;
    let staff = fixtures::sign_in(&app, &sam, fixtures::PASSWORD).await?;
    let device = fixtures::sign_in(&app, &pair.both, fixtures::PASSWORD).await?;

    app.get("/console")
        .with_cookies_from(&staff)
        .await
        .assert_ok();
    app.get("/console")
        .with_cookies_from(&device)
        .await
        .assert_status(404);

    assert_eq!(
        refusals().await?,
        [(Some(pair.both.id), None, Some("not_staff".to_owned()))]
    );
    Ok(())
}

#[laravel::test]
async fn a_tab_of_another_company_is_refused_and_logged(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let device = fixtures::sign_in(&app, &pair.both, fixtures::PASSWORD).await?;
    working_in(&app, &device, pair.a.name).await;

    // A page of the company being worked in is served.
    app.get("/inbox")
        .with_cookies_from(&device)
        .header("x-recordant-company", pair.a.company.to_string())
        .await
        .assert_ok();
    assert_eq!(refusals().await?, []);

    // A page drawn for the other company is refused; the row names the
    // company being worked in.
    let refused = app
        .get("/inbox")
        .with_cookies_from(&device)
        .header("x-recordant-company", pair.b.company.to_string())
        .await;
    refused.assert_redirect_to("/inbox");
    assert_eq!(
        refusals().await?,
        [(
            Some(pair.both.id),
            Some(pair.a.company),
            Some("other_company_tab".to_owned()),
        )]
    );
    Ok(())
}

/// The refusal stands whether or not its row is written.
#[laravel::test]
async fn a_refusal_stands_without_its_row(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let jose_a = colleague(pair.a.colleague_email).await?;
    let device = fixtures::sign_in(&app, &jose_a, fixtures::PASSWORD).await?;
    db::query!(
        "ALTER TABLE security_log
         ADD CONSTRAINT no_refusals CHECK (event <> 'access.refused') NOT VALID"
    )
    .statement()
    .await?;

    app.get("/people")
        .with_cookies_from(&device)
        .await
        .assert_status(403);
    app.get("/console")
        .with_cookies_from(&device)
        .await
        .assert_status(404);
    Ok(())
}
