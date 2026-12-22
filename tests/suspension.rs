//! W1.1: a suspended company's people cannot sign in, and anyone already
//! signed in loses its pages on the next request. Its data stays exactly as
//! it was (`tests/companies.rs`), and reactivating gives everything back.

use app::tenancy::{DEACTIVATED, SUSPENDED};
use app::testing::{fixtures, look_alike};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

/// Suspend or reactivate, as the console's function does.
async fn set_status(company: Ulid, status: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE companies SET status = {status},
             suspended_at = CASE WHEN {status} = 'suspended' THEN now() END
         WHERE id = {company}"
    )
    .update()
    .await?;
    Ok(())
}

async fn password_step(app: &Application, email: &str, password: &str) -> TestResponse {
    app.post("/login")
        .form([("email", email), ("password", password)])
        .await
}

#[laravel::test]
async fn a_suspended_companys_people_cannot_sign_in(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let jose = pair.a.colleague_email;
    set_status(pair.a.company, "suspended").await?;

    // The right password is refused with the reason, and no code step opens.
    let refused = password_step(&app, jose, fixtures::PASSWORD).await;
    refused.assert_invalid_messages(&[("email", "suspended")]);
    app.get("/login/mfa")
        .with_cookies_from(&refused)
        .await
        .assert_redirect_to("/login");

    // A wrong password says nothing about the suspension.
    let wrong = password_step(&app, jose, "not the password at all").await;
    wrong.assert_invalid_messages(&[("email", "do not match our records")]);
    assert!(!wrong.text().contains("suspended"));

    // Someone who also works for an active company signs in to that one.
    let maria = fixtures::sign_in(&app, &pair.both, fixtures::PASSWORD).await?;
    app.get("/inbox")
        .with_cookies_from(&maria)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("company", pair.b.name);

    // Reactivated, the company's people sign in again.
    set_status(pair.a.company, "active").await?;
    let user = app::models::User::query()
        .filter(app::models::User::email.eq(jose))
        .first()
        .await?
        .expect("jose exists");
    fixtures::sign_in(&app, &user, fixtures::PASSWORD).await?;

    Ok(())
}

#[laravel::test]
async fn a_suspension_ends_access_on_the_next_request(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let user = app::models::User::query()
        .filter(app::models::User::email.eq(pair.a.colleague_email))
        .first()
        .await?
        .expect("jose exists");
    let session = fixtures::sign_in(&app, &user, fixtures::PASSWORD).await?;
    app.get("/inbox")
        .with_cookies_from(&session)
        .await
        .assert_ok();

    set_status(pair.a.company, "suspended").await?;

    let response = app.get("/inbox").with_cookies_from(&session).await;
    response.assert_status(403);
    assert!(
        response.text().contains(SUSPENDED),
        "the refusal does not say the company is suspended: {}",
        response.text()
    );

    Ok(())
}

/// Someone already signed in who has no company to work in is told which it
/// is: their access was turned off, or they never had any.
#[laravel::test]
async fn someone_without_a_company_is_told_why(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let jose = app::models::User::query()
        .filter(app::models::User::email.eq(pair.a.colleague_email))
        .first()
        .await?
        .expect("jose exists");
    db::query!("UPDATE memberships SET deactivated_at = now(), deactivated_by = {jose.id} WHERE user_id = {jose.id}")
        .update()
        .await?;
    let nobody = fixtures::user("Nobody", "nobody@nowhere.test").await?;
    for (person, reason) in [
        (jose, DEACTIVATED),
        (nobody, "You don't belong to a company yet."),
    ] {
        let refused = app.get("/inbox").acting_as(&person).await;
        refused.assert_status(403);
        let told = refused.text().replace("&#x27;", "'").replace("&#39;", "'");
        assert!(told.contains(reason), "{reason}");
    }
    Ok(())
}
