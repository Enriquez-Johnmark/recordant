//! W1.4 (D-145): the page an invitation link opens. It names the company,
//! the inviter and the role, then offers what fits the visitor: a new person
//! chooses a password and goes on to two-step setup; someone with an account
//! signs in and joins; a staff address, another signed-in account or a link
//! that no longer works is explained. `tests/invitations.rs` covers the rules
//! underneath (expiry, one use, limits, the log).

use app::invitations::{self, InvitationEmail};
use app::mfa;
use app::models::User;
use app::testing::{fixtures, look_alike, reentered};
use laravel::auth::MustVerifyEmail;
use laravel::db;
use laravel::mail;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

const NEW_PASSWORD: &str = "a quiet harbour in Iloilo";

async fn role(company: Ulid, name: &str) -> laravel::Result<Ulid> {
    let id: Option<Ulid> =
        db::query!("SELECT id FROM roles WHERE company_id = {company} AND name = {name}")
            .scalar()
            .await?;
    Ok(id.expect("a preset role"))
}

/// Maria, an admin of company A, invites `email` as Staff; the link's token.
async fn invite(pair: &look_alike::Pair, email: &str, name: &str) -> laravel::Result<String> {
    let mail = mail::fake();
    let staff = role(pair.a.company, "Staff").await?;
    invitations::send(&reentered(), pair.a.company, &pair.both, email, name, staff).await?;
    let queued = mail.queued::<InvitationEmail>();
    let url = &queued.last().expect("an invitation email").mailable().url;
    Ok(url.rsplit('/').next().expect("a token").to_owned())
}

async fn find(email: &str) -> laravel::Result<Option<User>> {
    User::query().filter(User::email.eq(email)).first().await
}

async fn memberships(user_id: i64) -> laravel::Result<Vec<Ulid>> {
    let rows = db::query!(
        "SELECT company_id FROM memberships WHERE user_id = {user_id} ORDER BY company_id"
    )
    .select()
    .await?;
    rows.iter().map(|row| row.try_get("company_id")).collect()
}

#[track_caller]
fn offers(page: &TestResponse, offer: &str) {
    page.assert_ok()
        .assert_inertia()
        .component("invitations/Show")
        .equals("offer", offer);
}

/// The page names the company, the inviter and the role, never the token's
/// hash; a new address is offered an account, and accepting it leads to
/// two-step setup, then recovery codes, then the Inbox, without the password
/// again.
#[laravel::test]
async fn a_new_person_accepts_and_sets_up_two_step_sign_in(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let token = invite(&pair, "ana@example.test", "Ana Cruz").await?;
    let link = format!("/invitations/{token}");

    let page = app.get(&link).await;
    offers(&page, "new");
    page.assert_inertia()
        .equals("invitation.company", pair.a.name)
        .equals("invitation.inviter", "Maria Santos")
        .equals("invitation.role", "Staff")
        .equals("invitation.email", "ana@example.test")
        .equals("invitation.name", "Ana Cruz")
        .has("invitation.expires_at")
        .missing("invitation.company_id")
        .equals("signed_in_as", serde_json::Value::Null);
    assert!(!page.text().contains(&invitations::hash(&token)));

    // A weak password or a mismatch makes no account.
    app.post(&link)
        .form([
            ("name", "Ana Cruz"),
            ("password", "password"),
            ("password_confirmation", "password"),
        ])
        .await
        .assert_invalid(&["password"]);
    app.post(&link)
        .form([
            ("name", "Ana Cruz"),
            ("password", NEW_PASSWORD),
            ("password_confirmation", "something else entirely"),
        ])
        .await
        .assert_invalid(&["password"]);
    app.post(&link)
        .form([
            ("name", ""),
            ("password", NEW_PASSWORD),
            ("password_confirmation", NEW_PASSWORD),
        ])
        .await
        .assert_invalid(&["name"]);
    assert!(find("ana@example.test").await?.is_none());

    let accepted = app
        .post(&link)
        .form([
            ("name", " Ana C. Cruz "),
            ("password", NEW_PASSWORD),
            ("password_confirmation", NEW_PASSWORD),
        ])
        .await;
    accepted.assert_redirect_to("/mfa/setup").assert_guest();
    let ana = find("ana@example.test").await?.expect("an account");
    assert_eq!(ana.name, "Ana C. Cruz");
    assert!(ana.has_verified_email());
    assert_eq!(memberships(ana.id).await?, vec![pair.a.company]);

    // Still not signed in: the second step comes first.
    let setup = app.get("/mfa/setup").with_cookies_from(&accepted).await;
    setup.assert_inertia().component("auth/MfaSetup").flash(
        "status",
        "Your account is ready. Now add a second step for signing in.",
    );
    let secret = setup
        .assert_inertia()
        .prop("secret")
        .and_then(|secret| secret.as_str())
        .expect("a secret")
        .to_owned();
    let code = mfa::code_at(&secret, mfa::now())?;
    let enrolled = app
        .post("/mfa/setup")
        .with_cookies_from(&setup)
        .form([("code", code.as_str())])
        .await;
    enrolled.assert_redirect_to("/mfa/recovery-codes");
    let saved = app
        .post("/mfa/recovery-codes")
        .with_cookies_from(&enrolled)
        .form([("saved", "1")])
        .await;
    saved.assert_redirect_to("/inbox");
    app.get("/inbox")
        .with_cookies_from(&saved)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Inbox");

    // The link worked once.
    offers(&app.get(&link).await, "gone");
    app.post(&link)
        .form([
            ("name", "Someone Else"),
            ("password", NEW_PASSWORD),
            ("password_confirmation", NEW_PASSWORD),
        ])
        .await
        .assert_redirect_to(&link);
    assert_eq!(memberships(ana.id).await?, vec![pair.a.company]);
    Ok(())
}

/// An address with an account signs in (both steps) and comes back to join;
/// the form for a new person changes nothing for it.
#[laravel::test]
async fn someone_with_an_account_signs_in_to_join(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    // Lea has an account but works for no company yet.
    let lea = fixtures::user("Lea Tan", "lea@example.test").await?;
    let token = invite(&pair, "lea@example.test", "Lea Tan").await?;
    let link = format!("/invitations/{token}");

    offers(&app.get(&link).await, "sign_in");
    // The new-person form does not make a second account or take over hers.
    app.post(&link)
        .form([
            ("name", "Not Lea"),
            ("password", NEW_PASSWORD),
            ("password_confirmation", NEW_PASSWORD),
        ])
        .await
        .assert_redirect_to(&link);
    let after = find("lea@example.test").await?.expect("her account");
    assert_eq!(after.name, "Lea Tan");
    assert!(memberships(lea.id).await?.is_empty());
    assert!(fixtures::sign_in(&app, &lea, NEW_PASSWORD).await.is_err());

    // "Sign in to join": to sign-in, then back here.
    let join = format!("{link}/join");
    let guest = app.get(&join).await;
    guest.assert_redirect_to("/login");
    let secret = mfa::new_secret();
    let encrypted = mfa::encrypt(&secret)?;
    db::query!(
        "UPDATE users SET mfa_secret = {encrypted}, mfa_confirmed_at = now() WHERE id = {lea.id}"
    )
    .update()
    .await?;
    let password = app
        .post("/login")
        .with_cookies_from(&guest)
        .form([
            ("email", "lea@example.test"),
            ("password", fixtures::PASSWORD),
        ])
        .await;
    password.assert_redirect_to("/login/mfa");
    let code = mfa::code_at(&secret, mfa::now())?;
    let second = app
        .post("/login/mfa")
        .with_cookies_from(&password)
        .form([("code", code.as_str())])
        .await;
    // Lea never had recovery codes: she saves them first.
    second.assert_redirect_to("/mfa/recovery-codes");
    let saved = app
        .post("/mfa/recovery-codes")
        .with_cookies_from(&second)
        .form([("saved", "1")])
        .await;
    saved.assert_redirect_to(&join);
    let back = app.get(&join).with_cookies_from(&saved).await;
    back.assert_redirect_to(&link);
    offers(&app.get(&link).with_cookies_from(&back).await, "join");

    let joined = app.post(&join).with_cookies_from(&back).await;
    joined.assert_redirect_to("/inbox");
    app.get("/inbox")
        .with_cookies_from(&joined)
        .await
        .assert_inertia()
        .flash("toast", format!("You've joined {}.", pair.a.name));
    assert_eq!(memberships(lea.id).await?, vec![pair.a.company]);

    // Joining again, or opening the link again, changes nothing.
    app.post(&join)
        .with_cookies_from(&joined)
        .await
        .assert_redirect_to(&link);
    offers(&app.get(&link).with_cookies_from(&joined).await, "gone");
    assert_eq!(memberships(lea.id).await?, vec![pair.a.company]);

    // An invitation that slipped through to her again says she is already
    // a member, and changes nothing.
    let company = pair.a.company;
    let id = laravel::str::ulid();
    let again = invitations::hash("lea-again");
    let viewer = role(company, "Viewer").await?;
    db::query!(
        "INSERT INTO invitations (company_id, id, email, name, role_id, token_hash, invited_by, sent_at, expires_at)
         VALUES ({company}, {id}, 'lea@example.test', 'Lea Tan', {viewer}, {again}, {pair.both.id}, now(), now() + interval '1 day')"
    )
    .insert()
    .await?;
    let member = app
        .post("/invitations/lea-again/join")
        .with_cookies_from(&joined)
        .await;
    member.assert_redirect_to("/inbox");
    app.get("/inbox")
        .with_cookies_from(&member)
        .await
        .assert_inertia()
        .flash("toast", "You're already a member of this company.");
    assert_eq!(memberships(lea.id).await?, vec![company]);
    Ok(())
}

/// Signed in as someone else, the page says so and offers to sign out; the
/// join is refused. A staff address cannot use a link at all.
#[laravel::test]
async fn another_account_or_a_staff_address_cannot_join(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let token = invite(&pair, "ana@example.test", "Ana Cruz").await?;
    let link = format!("/invitations/{token}");
    // Jose, of company B, opens a link meant for Ana.
    let jose = find(pair.b.colleague_email).await?.expect("Jose");

    let page = app.get(&link).acting_as(&jose).await;
    offers(&page, "other_account");
    page.assert_inertia()
        .equals("signed_in_as", pair.b.colleague_email);
    app.post(format!("{link}/join"))
        .acting_as(&jose)
        .await
        .assert_redirect_to(&link);
    // The new-person form does nothing for someone signed in.
    app.post(&link)
        .acting_as(&jose)
        .form([
            ("name", "Ana Cruz"),
            ("password", NEW_PASSWORD),
            ("password_confirmation", NEW_PASSWORD),
        ])
        .await
        .assert_redirect_to(&link);
    assert!(find("ana@example.test").await?.is_none());
    assert!(!memberships(jose.id).await?.contains(&pair.a.company));
    offers(&app.get(&link).await, "new");

    // A staff address: whether signed in or not.
    let sam = fixtures::staff("Sam Cruz", "sam@recordant.test").await?;
    let token = invite(&pair, "sam@recordant.test", "Sam Cruz").await?;
    let link = format!("/invitations/{token}");
    offers(&app.get(&link).await, "staff");
    offers(&app.get(&link).acting_as(&sam).await, "staff");
    app.post(format!("{link}/join"))
        .acting_as(&sam)
        .await
        .assert_redirect_to(&link);
    assert!(memberships(sam.id).await?.is_empty());
    Ok(())
}

/// A link that expired, was cancelled or never existed says so, and the page
/// shows nothing of the invitation.
#[laravel::test]
async fn a_link_that_no_longer_works_says_so(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let token = invite(&pair, "ana@example.test", "Ana Cruz").await?;
    let link = format!("/invitations/{token}");
    offers(&app.get(&link).await, "new");

    app.travel((7 * 24 * 60 + 1).minutes());
    let page = app.get(&link).await;
    offers(&page, "gone");
    page.assert_inertia()
        .equals("invitation", serde_json::Value::Null)
        .equals("gone", invitations::GONE);
    assert!(!page.text().contains(pair.a.name));
    assert!(!page.text().contains("ana@example.test"));
    app.post(&link)
        .form([
            ("name", "Ana Cruz"),
            ("password", NEW_PASSWORD),
            ("password_confirmation", NEW_PASSWORD),
        ])
        .await
        .assert_redirect_to(&link);
    assert!(find("ana@example.test").await?.is_none());

    offers(&app.get("/invitations/not-a-real-token").await, "gone");
    Ok(())
}

/// W1.5 (D-146): someone already working in another company joins, then
/// confirms it's them before working in the new one, as for any switch;
/// until then they stay where they were.
#[laravel::test]
async fn someone_in_another_company_joins_then_confirms_to_switch(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    // Jose works only for B.
    let jose = find(pair.b.colleague_email).await?.expect("Jose");
    let token = invite(&pair, pair.b.colleague_email, "Jose Reyes").await?;
    let device = fixtures::sign_in(&app, &jose, fixtures::PASSWORD).await?;

    let joined = app
        .post(format!("/invitations/{token}/join"))
        .with_cookies_from(&device)
        .await;
    joined.assert_redirect_to(format!("/companies/{}/switch", pair.a.company));
    assert_eq!(memberships(jose.id).await?.len(), 2);

    app.get(format!("/companies/{}/switch", pair.a.company))
        .with_cookies_from(&device)
        .await
        .assert_inertia()
        .component("companies/Switch")
        .equals("current", pair.b.name)
        .flash(
            "status",
            format!(
                "You've joined {}. Confirm it's you to start working there.",
                pair.a.name
            ),
        );
    // Until then, Jose still works in B.
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_inertia()
        .equals("company", pair.b.name);
    Ok(())
}
