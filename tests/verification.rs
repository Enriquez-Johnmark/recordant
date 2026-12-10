//! W1.3: email verification before first use. The route sweep
//! (`tests/isolation.rs`) shows an unverified person reaches no company
//! route; these tests cover the link itself.

use app::models::User;
use app::testing::fixtures;
use laravel::auth::VerificationEmail;
use laravel::mail;
use laravel::testing::prelude::*;

async fn verified_at(user: &User) -> laravel::Result<bool> {
    Ok(User::find(user.id)
        .await?
        .is_some_and(|user| user.email_verified_at.is_some()))
}

/// The link in the last verification email queued.
fn last_link(mail: &mail::MailFake) -> String {
    let emails = mail.queued::<VerificationEmail>();
    emails
        .last()
        .expect("a verification email")
        .mailable()
        .url
        .clone()
}

#[laravel::test]
async fn signing_in_sends_a_link_that_opens_the_company(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let nora = fixtures::unverified_user("Nora Cruz", "nora@acme.test").await?;
    let acme = fixtures::company("Acme", "acme").await?;
    fixtures::member(acme, nora.id, "Staff").await?;

    let signed_in = fixtures::sign_in(&app, &nora, fixtures::PASSWORD).await?;
    mail.assert_queued_where::<VerificationEmail>(|queued| queued.has_to("nora@acme.test"));

    app.get("/inbox")
        .with_cookies_from(&signed_in)
        .await
        .assert_redirect_to("/verify-email");
    app.get("/verify-email")
        .with_cookies_from(&signed_in)
        .await
        .assert_inertia()
        .component("auth/VerifyEmail")
        .equals("email", "nora@acme.test");

    app.get(last_link(&mail))
        .with_cookies_from(&signed_in)
        .await
        .assert_redirect();
    assert!(verified_at(&nora).await?, "the link verified the address");
    app.get("/inbox")
        .with_cookies_from(&signed_in)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn a_link_works_only_for_its_person_and_only_for_60_minutes(
    app: Application,
) -> laravel::Result<()> {
    let mail = mail::fake();
    let nora = fixtures::unverified_user("Nora Cruz", "nora@acme.test").await?;
    let omar = fixtures::unverified_user("Omar Reyes", "omar@acme.test").await?;

    app.post("/verify-email")
        .acting_as(&nora)
        .await
        .assert_redirect();
    let link = last_link(&mail);

    // Someone else signed in cannot use Nora's link, for her or for himself.
    app.get(&link)
        .acting_as(&omar)
        .await
        .assert_redirect_to("/verify-email");
    assert!(!verified_at(&nora).await? && !verified_at(&omar).await?);

    // A changed link is refused.
    let tampered = link.replacen("/verify-email/", "/verify-email/9", 1);
    app.get(&tampered)
        .acting_as(&nora)
        .await
        .assert_redirect_to("/verify-email");
    assert!(!verified_at(&nora).await?);

    // An old link is refused; the same link opened in time works.
    app.travel(61.minutes());
    app.get(&link)
        .acting_as(&nora)
        .await
        .assert_redirect_to("/verify-email");
    assert!(!verified_at(&nora).await?);

    app.post("/verify-email")
        .acting_as(&nora)
        .await
        .assert_redirect();
    app.travel(59.minutes());
    app.get(last_link(&mail))
        .acting_as(&nora)
        .await
        .assert_redirect();
    assert!(verified_at(&nora).await?);

    Ok(())
}

#[laravel::test]
async fn a_verified_person_gets_no_more_links(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    let ana = fixtures::user("Ana Lim", "ana@acme.test").await?;

    app.post("/verify-email")
        .acting_as(&ana)
        .await
        .assert_redirect();
    app.get("/verify-email")
        .acting_as(&ana)
        .await
        .assert_redirect();
    mail.assert_nothing_sent();

    Ok(())
}
