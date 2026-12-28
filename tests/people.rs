//! W1.4: the People page (D-145). A company admin sees the members and the
//! open invitations, invites, re-sends and cancels. Sending and re-sending
//! need a password re-entry; cancelling does not. The admin is told
//! "Invitation sent" whether or not the address has an account. Company B's
//! invitations are swept with every route in `tests/isolation.rs`; the
//! invitations themselves are tested in `tests/invitations.rs`.

use app::invitations::{self, InvitationEmail};
use app::models::User;
use app::reentry::NEEDED;
use app::testing::fixtures;
use app::testing::look_alike::{self, Pair};
use laravel::db;
use laravel::mail;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;

async fn role(company: Ulid, name: &str) -> laravel::Result<String> {
    let id: Option<Ulid> =
        db::query!("SELECT id FROM roles WHERE company_id = {company} AND name = {name}")
            .scalar()
            .await?;
    Ok(id.expect("a preset role").to_string())
}

/// Maria, an admin of both look-alike companies, signed in: signing in
/// starts the ten minutes of a password re-entry (W1.9).
async fn admin_signed_in(app: &Application, pair: &Pair) -> laravel::Result<TestResponse> {
    fixtures::sign_in(app, &pair.both, fixtures::PASSWORD).await
}

/// The People page that follows `response`.
async fn people_after(app: &Application, response: &TestResponse) -> TestResponse {
    response.assert_redirect_to("/people");
    app.get("/people").with_cookies_from(response).await
}

#[laravel::test]
async fn an_admin_sees_members_roles_and_open_invitations(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let signed_in = admin_signed_in(&app, &pair).await?;
    let staff = role(pair.a.company, "Staff").await?;

    let sent = app
        .post("/people/invitations")
        .with_cookies_from(&signed_in)
        .form([
            ("name", " Ana Reyes "),
            ("email", "Ana.Reyes@Example.test"),
            ("role", staff.as_str()),
        ])
        .await;
    sent.assert_valid(&[]);
    people_after(&app, &sent)
        .await
        .assert_ok()
        .assert_inertia()
        .component("people/Index")
        .flash("status", "Invitation sent to ana.reyes@example.test.")
        .has_count("members", 2)
        .equals("members.0.name", "Jose Reyes")
        .equals("members.0.role", "Staff")
        .equals("members.1.name", "Maria Santos")
        .equals("members.1.role", "Admin")
        .has_count("invitations", 1)
        .equals("invitations.0.name", "Ana Reyes")
        .equals("invitations.0.email", "ana.reyes@example.test")
        .equals("invitations.0.role", "Staff")
        .equals("invitations.0.expired", false)
        .has_count("roles", 3)
        .equals("roles.0.name", "Admin")
        .equals("open_limit", 50)
        .equals("days", 7);

    // A week later the invitation shows as expired, still listed so the
    // admin can re-send or cancel it.
    app.travel((7 * 24 * 60 + 1).minutes());
    app.get("/people")
        .acting_as(&pair.both)
        .with_session(json!({ "company_id": pair.a.company.to_string() }))
        .await
        .assert_inertia()
        .equals("invitations.0.expired", true);

    // An accepted invitation becomes a member, and a cancelled one goes.
    let mail = mail::fake();
    let viewer = role(pair.a.company, "Viewer").await?;
    invitations::send(
        &app::testing::reentered(),
        pair.a.company,
        &pair.both,
        "lea@example.test",
        "Lea Tan",
        viewer.parse()?,
    )
    .await?;
    let queued = mail.queued::<InvitationEmail>();
    let url = &queued.last().expect("an invitation email").mailable().url;
    let token = url.rsplit('/').next().expect("a token");
    let password = laravel::hash::Password::from("a quiet harbour in Iloilo");
    invitations::accept_as_new_person(token, "Lea Tan", &password)
        .await?
        .expect("Lea joins");
    let ana: Option<Ulid> =
        db::query!("SELECT id FROM invitations WHERE email = 'ana.reyes@example.test'")
            .scalar()
            .await?;
    let cancelled = app
        .delete(format!(
            "/people/invitations/{}",
            ana.expect("Ana's invitation")
        ))
        .acting_as(&pair.both)
        .with_session(json!({ "company_id": pair.a.company.to_string() }))
        .await;
    cancelled.assert_redirect_to("/people");
    app.get("/people")
        .acting_as(&pair.both)
        .with_session(json!({ "company_id": pair.a.company.to_string() }))
        .await
        .assert_inertia()
        .has_count("invitations", 0)
        .has_count("members", 3)
        .equals("members.1.name", "Lea Tan")
        .equals("members.1.role", "Viewer");

    Ok(())
}

#[laravel::test]
async fn only_admins_reach_the_people_page(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let jose = User::with_email(pair.a.colleague_email)
        .await?
        .expect("Jose");

    app.get("/people").await.assert_redirect_to("/login");
    app.get("/people")
        .acting_as(&jose)
        .await
        .assert_forbidden()
        .assert_see("Only company admins");
    // Someone who is not an admin is refused before being asked for their
    // password: a re-entry would lead nowhere.
    let staff = role(pair.a.company, "Staff").await?;
    let session = json!({ "company_id": pair.a.company.to_string() });
    app.post("/people/invitations")
        .acting_as(&jose)
        .with_session(session.clone())
        .form([
            ("name", "Ana"),
            ("email", "ana@example.test"),
            ("role", staff.as_str()),
        ])
        .await
        .assert_forbidden();
    let any = laravel::str::ulid();
    app.post(format!("/people/invitations/{any}/resend"))
        .acting_as(&jose)
        .with_session(session.clone())
        .await
        .assert_forbidden();
    app.delete(format!("/people/invitations/{any}"))
        .acting_as(&jose)
        .with_session(session)
        .await
        .assert_forbidden();
    // Our staff belong to no company: there is no such page for them (W9.1).
    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;
    app.get("/people").acting_as(&sam).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn sending_and_resending_need_a_reentry_and_cancelling_does_not(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let staff = role(pair.a.company, "Staff").await?;
    let mail = mail::fake();
    let session = json!({ "company_id": pair.a.company.to_string() });

    app.post("/people/invitations")
        .acting_as(&pair.both)
        .with_session(session.clone())
        .form([
            ("name", "Ana"),
            ("email", "ana@example.test"),
            ("role", staff.as_str()),
        ])
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    mail.assert_nothing_sent();

    let signed_in = admin_signed_in(&app, &pair).await?;
    app.post("/people/invitations")
        .with_cookies_from(&signed_in)
        .form([
            ("name", "Ana"),
            ("email", "ana@example.test"),
            ("role", staff.as_str()),
        ])
        .await
        .assert_valid(&[]);
    mail.assert_queued_times::<InvitationEmail>(1);
    let id: Option<Ulid> = db::query!("SELECT id FROM invitations").scalar().await?;
    let id = id.expect("an invitation");

    app.post(format!("/people/invitations/{id}/resend"))
        .acting_as(&pair.both)
        .with_session(session.clone())
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    mail.assert_queued_times::<InvitationEmail>(1);

    let resent = app
        .post(format!("/people/invitations/{id}/resend"))
        .with_cookies_from(&signed_in)
        .await;
    people_after(&app, &resent).await.assert_inertia().flash(
        "status",
        "Invitation sent again. The earlier link no longer works.",
    );
    mail.assert_queued_times::<InvitationEmail>(2);

    let cancelled = app
        .delete(format!("/people/invitations/{id}"))
        .acting_as(&pair.both)
        .with_session(session)
        .await;
    cancelled.assert_redirect_to("/people");
    app.get("/people")
        .acting_as(&pair.both)
        .with_cookies_from(&cancelled)
        .await
        .assert_inertia()
        .flash("status", "Invitation cancelled. Its link no longer works.")
        .has_count("invitations", 0);

    Ok(())
}

#[laravel::test]
async fn the_admin_is_never_told_whether_an_address_has_an_account(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let staff = role(pair.a.company, "Staff").await?;
    let signed_in = admin_signed_in(&app, &pair).await?;
    let mail = mail::fake();

    // Company B's colleague has an account; the other address has none.
    for email in [pair.b.colleague_email, "nobody-yet@example.test"] {
        let sent = app
            .post("/people/invitations")
            .with_cookies_from(&signed_in)
            .form([
                ("name", "Someone"),
                ("email", email),
                ("role", staff.as_str()),
            ])
            .await;
        people_after(&app, &sent)
            .await
            .assert_inertia()
            .flash("status", format!("Invitation sent to {email}.").as_str());
    }
    mail.assert_queued_times::<InvitationEmail>(2);
    // The same email for both: nothing in it depends on an account.
    let queued = mail.queued::<InvitationEmail>();
    assert_eq!(queued[0].subject(), queued[1].subject());

    Ok(())
}

#[laravel::test]
async fn a_bad_invitation_is_refused_with_its_reason(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let staff = role(pair.a.company, "Staff").await?;
    let b_staff = role(pair.b.company, "Staff").await?;
    let signed_in = admin_signed_in(&app, &pair).await?;
    let mail = mail::fake();
    let invite = |name: &'static str, email: &'static str, role: String| {
        app.post("/people/invitations")
            .with_cookies_from(&signed_in)
            .form([
                ("name", name.to_owned()),
                ("email", email.to_owned()),
                ("role", role),
            ])
    };

    invite("Ana", "not an address", staff.clone())
        .await
        .assert_invalid(&["email"]);
    invite("", "ana@example.test", staff.clone())
        .await
        .assert_invalid(&["name"]);
    invite("Ana", "ana@example.test", "not-a-ulid".to_owned())
        .await
        .assert_invalid(&["role"]);
    invite("Ana", "ana@example.test", b_staff)
        .await
        .assert_invalid_messages(&[("role", invitations::NO_SUCH_ROLE)]);
    invite("Jose", pair.a.colleague_email, staff.clone())
        .await
        .assert_invalid_messages(&[("email", invitations::ALREADY_MEMBER)]);
    mail.assert_nothing_sent();

    invite("Ana", "ana@example.test", staff.clone())
        .await
        .assert_valid(&[]);
    invite("Ana", "ana@example.test", staff)
        .await
        .assert_invalid_messages(&[("email", invitations::ALREADY_INVITED)]);
    mail.assert_queued_times::<InvitationEmail>(1);

    Ok(())
}
