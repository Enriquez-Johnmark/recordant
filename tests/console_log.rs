//! W1.10 (D-148): our staff's actions in our Security log. Creating,
//! suspending and reactivating a company, inviting its first admin,
//! re-sending and cancelling that invitation, and `staff:create` are each a
//! row naming the staff member and the company. An action without its row
//! answers an error.

mod support;

use app::models::User;
use app::testing::{fixtures, look_alike};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::prelude::*;
use support::security::rows;

/// The log's console rows, as (event, staff member, about whom, company).
async fn console_rows() -> laravel::Result<Vec<(String, Option<i64>, Option<i64>, Option<Ulid>)>> {
    let mut found: Vec<_> = rows()
        .await?
        .into_iter()
        .filter(|row| row.event.starts_with("console."))
        .map(|row| (row.event, row.actor, row.subject_user, row.company))
        .collect();
    found.sort();
    Ok(found)
}

fn by(event: &str, sam: &User, company: Ulid) -> (String, Option<i64>, Option<i64>, Option<Ulid>) {
    (event.to_owned(), Some(sam.id), None, Some(company))
}

async fn company_id(slug: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> = db::query!("SELECT id FROM companies WHERE slug = {slug}")
        .scalar()
        .await?;
    id.ok_or_else(|| laravel::Error::msg("no such company"))
}

#[laravel::test]
async fn every_console_action_is_logged(app: Application) -> laravel::Result<()> {
    let _mail = laravel::mail::fake();
    let pair = look_alike::create().await?;
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;
    let device = fixtures::sign_in(&app, &sam, fixtures::PASSWORD).await?;

    app.post("/console/companies")
        .with_cookies_from(&device)
        .form([
            ("name", "Carmen Foods"),
            ("legal_name", "Carmen Foods Inc."),
            ("tin", ""),
        ])
        .await
        .assert_redirect_to("/console");
    let carmen = company_id("carmen-foods").await?;

    // Suspending is a suspension's row, not a reactivation's: checked before
    // the reactivation, since the rows are compared as a set below.
    let a = pair.a.company;
    app.post(format!("/console/companies/{a}/suspend"))
        .with_cookies_from(&device)
        .await
        .assert_redirect_to("/console");
    assert!(
        console_rows()
            .await?
            .contains(&by("console.company_suspended", &sam, a))
    );
    app.post(format!("/console/companies/{a}/reactivate"))
        .with_cookies_from(&device)
        .await
        .assert_redirect_to("/console");
    app.post(format!("/console/companies/{carmen}/admin-invitation"))
        .with_cookies_from(&device)
        .form([("name", "Ana Lim"), ("email", "ana@carmen.test")])
        .await
        .assert_redirect_to("/console");
    app.post(format!(
        "/console/companies/{carmen}/admin-invitation/resend"
    ))
    .with_cookies_from(&device)
    .await
    .assert_redirect_to("/console");
    app.delete(format!("/console/companies/{carmen}/admin-invitation"))
        .with_cookies_from(&device)
        .await
        .assert_redirect_to("/console");

    // Company B is untouched, and named nowhere.
    let mut expected = vec![
        by("console.company_created", &sam, carmen),
        by("console.company_suspended", &sam, a),
        by("console.company_reactivated", &sam, a),
        by("console.first_admin_invited", &sam, carmen),
        by("console.first_admin_invitation_resent", &sam, carmen),
        by("console.first_admin_invitation_cancelled", &sam, carmen),
    ];
    expected.sort();
    let found = console_rows().await?;
    assert_eq!(found, expected);
    assert!(found.iter().all(|row| row.3 != Some(pair.b.company)));
    Ok(())
}

#[laravel::test]
async fn a_new_staff_account_is_logged(app: Application) -> laravel::Result<()> {
    app.command_args(["staff:create", "sam@recordant.test", "Sam Cruz"])
        .await
        .assert_successful();
    let sam = User::with_email("sam@recordant.test")
        .await?
        .ok_or_else(|| laravel::Error::msg("no staff account"))?;

    assert_eq!(
        console_rows().await?,
        [("console.staff_created".to_owned(), None, Some(sam.id), None)]
    );
    Ok(())
}

/// The company is suspended, but without its row the answer is an error.
#[laravel::test]
async fn an_action_without_its_row_answers_an_error(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;
    let device = fixtures::sign_in(&app, &sam, fixtures::PASSWORD).await?;
    db::query!(
        "ALTER TABLE security_log
         ADD CONSTRAINT no_console CHECK (event NOT LIKE 'console.%') NOT VALID"
    )
    .statement()
    .await?;

    let refused = app
        .post(format!("/console/companies/{}/suspend", pair.a.company))
        .with_cookies_from(&device)
        .await;
    assert!(refused.status().is_server_error(), "{}", refused.status());
    Ok(())
}
