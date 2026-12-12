//! W1.5 (D-146): several companies per person. After signing in, a person
//! lands in the company they worked in last; the switcher names their other
//! active companies; every switch asks for the second step again, and tabs
//! still on the old company are refused.

mod support;

use app::http::handlers::switching::{WRONG_CODE, WRONG_PASSKEY};
use app::lockout::LOCKED;
use app::models::User;
use app::tenancy::{self, Named};
use app::testing::{fixtures, look_alike, reentered};
use app::{mfa, passkeys, recovery};
use laravel::db;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::passkey::Device;
use webauthn_rs::prelude::RegisterPublicKeyCredential;

/// Mark `user`'s membership of `company` as used `minutes_ago`, as the app
/// role does inside that company.
async fn used(company: Ulid, user_id: i64, minutes_ago: i32) -> laravel::Result<u64> {
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "UPDATE memberships SET last_used_at = now() - make_interval(mins => {minutes_ago}::int)
             WHERE user_id = {user_id}"
        )
        .update()
        .await
    })
    .await
}

/// The sign-in lookup puts the company used last first; companies never used
/// keep their old order (oldest first) after those that were.
#[laravel::test]
async fn the_company_used_last_comes_first(_app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    let c = fixtures::company("Bago Hardware", "bago").await?;
    fixtures::member(c, pair.both.id, "Viewer").await?;
    let maria = pair.both.id;

    // Never used: the oldest first, as before W1.5.
    assert_eq!(tenancy::company_ids_for(maria).await?, vec![a, b, c]);

    // Inside a company, the app role reaches only that company's membership.
    assert_eq!(used(b, maria, 10).await?, 1);
    assert_eq!(tenancy::company_ids_for(maria).await?, vec![b, a, c]);
    assert_eq!(used(c, maria, 5).await?, 1);
    assert_eq!(tenancy::company_ids_for(maria).await?, vec![c, b, a]);

    // Another person's order is their own.
    let jose = fixtures::user("Lea Tan", "lea@example.test").await?;
    fixtures::member(a, jose.id, "Staff").await?;
    fixtures::member(b, jose.id, "Staff").await?;
    assert_eq!(tenancy::company_ids_for(jose.id).await?, vec![a, b]);

    // A suspended company leaves the list, wherever it stood.
    db::query!("SELECT console_set_company_status({c}, 'suspended')")
        .select()
        .await?;
    assert_eq!(tenancy::company_ids_for(maria).await?, vec![b, a]);
    Ok(())
}

/// The switcher's names: only the person's own active companies, by name,
/// also when asked from inside another company.
#[laravel::test]
async fn the_switcher_names_only_the_persons_active_companies(
    _app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let c = fixtures::company("Bago Hardware", "bago").await?;
    fixtures::member(c, pair.both.id, "Viewer").await?;
    // A company Maria does not belong to.
    fixtures::company("Aklan Rice Mill", "aklan").await?;

    let named = |id: Ulid, name: &str| Named {
        id,
        name: name.to_owned(),
    };
    let expected = vec![
        named(c, "Bago Hardware"),
        named(pair.a.company, pair.a.name),
        named(pair.b.company, pair.b.name),
    ];
    assert_eq!(tenancy::companies_of(pair.both.id).await?, expected);

    // From inside company A, as the app role: the lookup reads only what it
    // must, so it answers the same.
    let inside: Vec<(Ulid, String)> = tenancy::within(pair.a.company, async |tx| {
        let rows = db::query!(
            tx,
            "SELECT company_id, name FROM user_companies({pair.both.id})"
        )
        .select()
        .await?;
        rows.iter()
            .map(|row| Ok((row.try_get("company_id")?, row.try_get("name")?)))
            .collect()
    })
    .await?;
    assert_eq!(inside.len(), 3);

    // Jose works only for A: he sees A alone.
    let jose: Option<i64> =
        db::query!("SELECT id FROM users WHERE email = {pair.a.colleague_email}")
            .scalar()
            .await?;
    assert_eq!(
        tenancy::companies_of(jose.expect("Jose")).await?,
        vec![named(pair.a.company, pair.a.name)]
    );

    db::query!("SELECT console_set_company_status({c}, 'suspended')")
        .select()
        .await?;
    assert_eq!(tenancy::companies_of(pair.both.id).await?, expected[1..]);
    Ok(())
}

/// Sign `user` in, then give them an authenticator app whose secret the test
/// knows, with no code used yet. Returns the session and the secret.
async fn signed_in(app: &Application, user: &User) -> laravel::Result<(TestResponse, String)> {
    let device = fixtures::sign_in(app, user, fixtures::PASSWORD).await?;
    let secret = mfa::new_secret();
    let encrypted = mfa::encrypt(&secret)?;
    db::query!(
        "UPDATE users SET mfa_secret = {encrypted}, mfa_last_step = NULL WHERE id = {user.id}"
    )
    .update()
    .await?;
    Ok((device, secret))
}

/// The right code now.
fn right(secret: &str) -> String {
    mfa::code_at(secret, mfa::now()).expect("a code")
}

/// A well-formed code from ten minutes ahead: never valid now.
fn wrong(secret: &str) -> String {
    mfa::code_at(secret, mfa::now() + 600).expect("a code")
}

fn switch(company: Ulid) -> String {
    format!("/companies/{company}/switch")
}

async fn with_code(
    app: &Application,
    device: &TestResponse,
    company: Ulid,
    code: &str,
) -> TestResponse {
    app.post(switch(company))
        .with_cookies_from(device)
        .from(&switch(company))
        .form([("code", code)])
        .await
}

/// The company the Inbox is drawn for.
async fn working_in(app: &Application, device: &TestResponse, name: &str) {
    app.get("/inbox")
        .with_cookies_from(device)
        .await
        .assert_inertia()
        .component("Inbox")
        .equals("company", name);
}

/// Give `user` a passkey on `device`, as someone who added one before.
async fn with_passkey(user: &User, device: &mut Device) -> laravel::Result<()> {
    let (options, state) = passkeys::start_registration(user, &[])?;
    let answer = device.register(&serde_json::to_value(&options)?).await;
    let answer: RegisterPublicKeyCredential = serde_json::from_value(answer)?;
    let passkey = passkeys::finish_registration(&answer, &state)
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    passkeys::store(user.id, "Phone", &passkey).await?;
    Ok(())
}

async fn passkey_options(app: &Application, device: &TestResponse, company: Ulid) -> TestResponse {
    app.post(format!("{}/passkey/options", switch(company)))
        .with_cookies_from(device)
        .header("Accept", "application/json")
        .await
}

async fn with_passkey_answer(
    app: &Application,
    device: &TestResponse,
    company: Ulid,
    credential: &Value,
) -> TestResponse {
    app.post(format!("{}/passkey", switch(company)))
        .with_cookies_from(device)
        .from(&switch(company))
        .form([("credential", credential.to_string())])
        .await
}

#[laravel::test]
async fn a_switch_asks_for_a_fresh_code_and_moves_every_page_to_the_other_company(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    let (device, secret) = signed_in(&app, &pair.both).await?;
    working_in(&app, &device, pair.a.name).await;

    app.get(switch(b))
        .with_cookies_from(&device)
        .await
        .assert_inertia()
        .component("companies/Switch")
        .equals("company.id", b.to_string())
        .equals("company.name", pair.b.name)
        .equals("current", pair.a.name)
        .equals("app", true)
        .equals("passkey", false);

    // A wrong code changes nothing.
    with_code(&app, &device, b, &wrong(&secret))
        .await
        .assert_invalid_messages(&[("code", WRONG_CODE)]);
    working_in(&app, &device, pair.a.name).await;

    // The right one lands on B's Inbox, and says so.
    let code = right(&secret);
    let switched = with_code(&app, &device, b, &code).await;
    switched.assert_redirect_to("/inbox");
    app.get("/inbox")
        .with_cookies_from(&switched)
        .await
        .assert_inertia()
        .equals("company", pair.b.name)
        .flash("toast", format!("You're now working in {}.", pair.b.name));

    // Every page is B's now: B's records answer, A's are not found.
    let inbox = app.get("/inbox").with_cookies_from(&device).await;
    assert!(inbox.text().contains(&pair.b.ready_upload.to_string()));
    assert!(!inbox.text().contains(&pair.a.ready_upload.to_string()));
    app.get(format!("/uploads/{}", pair.b.ready_upload))
        .with_cookies_from(&device)
        .await
        .assert_ok();
    app.get(format!("/uploads/{}", pair.a.ready_upload))
        .with_cookies_from(&device)
        .await
        .assert_status(404);

    // Switching back asks again: the code just used does not work twice.
    with_code(&app, &device, a, &code)
        .await
        .assert_invalid_messages(&[("code", WRONG_CODE)]);
    working_in(&app, &device, pair.b.name).await;
    app.travel(30.seconds());
    with_code(&app, &device, a, &right(&secret))
        .await
        .assert_redirect_to("/inbox");
    working_in(&app, &device, pair.a.name).await;
    Ok(())
}

#[laravel::test]
async fn signing_in_lands_in_the_company_worked_in_last(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (device, secret) = signed_in(&app, &pair.both).await?;
    // A first sign-in: the oldest company.
    working_in(&app, &device, pair.a.name).await;

    with_code(&app, &device, pair.b.company, &right(&secret))
        .await
        .assert_redirect_to("/inbox");
    app.post("/logout").with_cookies_from(&device).await;

    app.travel(1.minutes());
    let again = fixtures::sign_in(&app, &pair.both, fixtures::PASSWORD).await?;
    working_in(&app, &again, pair.b.name).await;
    Ok(())
}

#[laravel::test]
async fn a_recovery_code_does_not_switch(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (device, _) = signed_in(&app, &pair.both).await?;
    let codes = recovery::replace(&reentered(), pair.both.id).await?;

    with_code(&app, &device, pair.b.company, &codes[0])
        .await
        .assert_invalid_messages(&[("code", WRONG_CODE)]);
    working_in(&app, &device, pair.a.name).await;
    // Nor was it used up.
    assert_eq!(recovery::remaining(pair.both.id).await?, 10);
    Ok(())
}

#[laravel::test]
async fn a_switch_ends_the_password_reentry(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (device, secret) = signed_in(&app, &pair.both).await?;

    // Signing in started the ten minutes of a re-entry (D-143)...
    app.post("/account/recovery-codes")
        .with_cookies_from(&device)
        .from("/account")
        .await
        .assert_redirect_to("/account");

    // ...and switching ends them.
    with_code(&app, &device, pair.b.company, &right(&secret))
        .await
        .assert_redirect_to("/inbox");
    app.post("/account/recovery-codes")
        .with_cookies_from(&device)
        .from("/account")
        .await
        .assert_invalid_messages(&[("reentry", app::reentry::NEEDED)]);
    Ok(())
}

#[laravel::test]
async fn wrong_switch_steps_are_slowed_count_toward_the_lockout_and_the_tenth_signs_out(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let b = pair.b.company;
    let (device, secret) = signed_in(&app, &pair.both).await?;

    for _ in 0..5 {
        with_code(&app, &device, b, &wrong(&secret))
            .await
            .assert_invalid_messages(&[("code", WRONG_CODE)]);
    }
    // Five a minute: the sixth is slowed down, even when right.
    let slowed = with_code(&app, &device, b, &right(&secret)).await;
    assert_eq!(slowed.status().as_u16(), 429);
    app.travel(61.seconds());

    for _ in 0..4 {
        with_code(&app, &device, b, &wrong(&secret))
            .await
            .assert_invalid_messages(&[("code", WRONG_CODE)]);
    }
    app.travel(61.seconds());

    // The tenth locks the address and ends this session, and says why.
    let locked = with_code(&app, &device, b, &wrong(&secret)).await;
    locked.assert_redirect_to("/login").assert_guest();
    app.get("/login")
        .with_cookies_from(&locked)
        .await
        .assert_inertia()
        .flash("status", LOCKED);
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_redirect_to("/login");
    app.post("/login")
        .form([
            ("email", pair.both.email.as_str()),
            ("password", fixtures::PASSWORD),
        ])
        .await
        .assert_invalid_messages(&[("email", LOCKED)]);
    Ok(())
}

#[laravel::test]
async fn an_address_locked_elsewhere_cannot_switch_but_stays_signed_in(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let b = pair.b.company;
    let (device, secret) = signed_in(&app, &pair.both).await?;

    // Someone else locks Maria's address from the sign-in page.
    for host in 1..=10 {
        app.post("/login")
            .from("/login")
            .with_ip([203, 0, 113, host])
            .form([("email", pair.both.email.as_str()), ("password", "wrong")])
            .await
            .assert_invalid(&["email"]);
    }

    with_code(&app, &device, b, &right(&secret))
        .await
        .assert_invalid_messages(&[("code", LOCKED)]);
    passkey_options(&app, &device, b).await.assert_status(422);
    with_passkey_answer(&app, &device, b, &serde_json::json!({}))
        .await
        .assert_invalid_messages(&[("credential", LOCKED)]);
    working_in(&app, &device, pair.a.name).await;
    Ok(())
}

#[laravel::test]
async fn only_the_persons_other_active_companies_can_be_switched_to(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let suspended = fixtures::company("Bago Hardware", "bago").await?;
    fixtures::member(suspended, pair.both.id, "Viewer").await?;
    db::query!("SELECT console_set_company_status({suspended}, 'suspended')")
        .select()
        .await?;
    let strangers = fixtures::company("Aklan Rice Mill", "aklan").await?;
    let (device, secret) = signed_in(&app, &pair.both).await?;

    // The company she is in, one she is not in, a suspended one of hers and
    // one that does not exist: all alike, and nothing is checked or spent.
    for company in [pair.a.company, strangers, suspended, laravel::str::ulid()] {
        app.get(switch(company))
            .with_cookies_from(&device)
            .await
            .assert_status(404);
        with_code(&app, &device, company, &right(&secret))
            .await
            .assert_status(404);
        passkey_options(&app, &device, company)
            .await
            .assert_status(404);
        with_passkey_answer(&app, &device, company, &serde_json::json!({}))
            .await
            .assert_status(404);
    }
    app.get("/companies/not-a-ulid/switch")
        .with_cookies_from(&device)
        .await
        .assert_status(404);
    working_in(&app, &device, pair.a.name).await;
    // The code was never spent: it still switches.
    with_code(&app, &device, pair.b.company, &right(&secret))
        .await
        .assert_redirect_to("/inbox");

    // Jose works only for A; our staff work in no company.
    let jose = User::query()
        .filter(User::email.eq(pair.a.colleague_email))
        .first()
        .await?
        .expect("Jose");
    let ops = fixtures::staff("Ops", "ops@recordant.test").await?;
    for person in [&jose, &ops] {
        app.get(switch(pair.b.company))
            .acting_as(person)
            .await
            .assert_status(404);
    }

    // A guest signs in first.
    app.get(switch(pair.b.company))
        .await
        .assert_redirect_to("/login");
    Ok(())
}

#[laravel::test]
async fn a_passkey_switches_and_only_the_persons_own_answer_counts(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    let mut phone = Device::new();
    with_passkey(&pair.both, &mut phone).await?;
    let (device, _) = signed_in(&app, &pair.both).await?;

    app.get(switch(b))
        .with_cookies_from(&device)
        .await
        .assert_inertia()
        .equals("passkey", true);

    let options = passkey_options(&app, &device, b).await.assert_ok().json();
    let answer = phone.authenticate(&options).await;
    let switched = with_passkey_answer(&app, &device, b, &answer).await;
    switched.assert_redirect_to("/inbox");
    working_in(&app, &device, pair.b.name).await;

    // The same answer again does not switch back: its ceremony is used up.
    with_passkey_answer(&app, &device, a, &answer)
        .await
        .assert_invalid_messages(&[("credential", WRONG_PASSKEY)]);

    // Nor does another person's passkey answer Maria's ceremony.
    let jose = User::query()
        .filter(User::email.eq(pair.b.colleague_email))
        .first()
        .await?
        .expect("Jose");
    let mut joses_phone = Device::new();
    with_passkey(&jose, &mut joses_phone).await?;
    // Someone at Maria's screen points her options at Jose's passkey.
    let mut options = passkey_options(&app, &device, a).await.assert_ok().json();
    let joses = &passkeys::of(jose.id).await?[0].passkey;
    options["publicKey"]["allowCredentials"] =
        serde_json::json!([{ "type": "public-key", "id": serde_json::to_value(joses.cred_id())? }]);
    let foreign = joses_phone.authenticate(&options).await;
    with_passkey_answer(&app, &device, a, &foreign)
        .await
        .assert_invalid_messages(&[("credential", WRONG_PASSKEY)]);
    working_in(&app, &device, pair.b.name).await;
    assert!(passkeys::of(jose.id).await?[0].last_used_at.is_none());

    // Her own does.
    let options = passkey_options(&app, &device, a).await.assert_ok().json();
    let answer = phone.authenticate(&options).await;
    with_passkey_answer(&app, &device, a, &answer)
        .await
        .assert_redirect_to("/inbox");
    working_in(&app, &device, pair.a.name).await;
    Ok(())
}

#[laravel::test]
async fn someone_without_a_passkey_gets_no_passkey_options(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (device, _) = signed_in(&app, &pair.both).await?;
    passkey_options(&app, &device, pair.b.company)
        .await
        .assert_status(403);
    Ok(())
}

/// An Inertia visit (`X-Inertia`) from a page drawn for `company`, with the
/// page's asset version, as the browser sends it.
async fn visit_from(
    app: &Application,
    device: &TestResponse,
    company: Option<&str>,
    uri: &str,
) -> TestResponse {
    // The asset version, from a page outside the guard.
    let version = app
        .get("/login")
        .await
        .assert_inertia()
        .page()
        .version
        .clone();
    let mut request = app
        .get(uri)
        .with_cookies_from(device)
        .header("X-Inertia", "true")
        .header("X-Inertia-Version", version)
        .header("X-Requested-With", "XMLHttpRequest");
    if let Some(company) = company {
        request = request.header("X-Recordant-Company", company);
    }
    request.await
}

async fn invitations(company: Ulid) -> laravel::Result<i64> {
    let count: Option<i64> =
        db::query!("SELECT count(*) FROM invitations WHERE company_id = {company}")
            .scalar()
            .await?;
    Ok(count.unwrap_or_default())
}

#[laravel::test]
async fn a_tab_still_on_the_old_company_is_refused_and_reloads_into_the_current_one(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company.to_string(), pair.b.company.to_string());
    let (device, secret) = signed_in(&app, &pair.both).await?;

    // Before the switch, a page of A is A's.
    visit_from(&app, &device, Some(&a), "/people")
        .await
        .assert_ok();

    // Another tab switches to B.
    with_code(&app, &device, pair.b.company, &right(&secret))
        .await
        .assert_redirect_to("/inbox");
    app.get("/inbox").with_cookies_from(&device).await;

    // A page visit from the old tab reloads into B's Inbox, and says why.
    let refused = visit_from(&app, &device, Some(&a), "/people").await;
    refused.assert_status(409);
    refused.assert_header("x-inertia-location", "/inbox");
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_inertia()
        .equals("company", pair.b.name)
        .flash(
            "toast",
            format!("You switched to {} in another tab.", pair.b.name),
        );

    // A form from the old tab does nothing in B: an invitation is not sent.
    let before = invitations(pair.b.company).await?;
    let form = app
        .post("/people/invitations")
        .with_cookies_from(&device)
        .header("X-Inertia", "true")
        .header("X-Recordant-Company", &a)
        .form([
            ("name", "Ana Reyes"),
            ("email", "ana.reyes@example.test"),
            ("role", b.as_str()),
        ])
        .await;
    form.assert_status(409);
    assert_eq!(invitations(pair.b.company).await?, before);

    // An upload from the old tab is told to reload.
    let upload = app
        .post("/uploads")
        .with_cookies_from(&device)
        .header("Accept", "application/json")
        .header("X-Recordant-Company", &a)
        .json(serde_json::json!({ "filename": "scan.pdf", "mime_type": "application/pdf", "size": 1 }))
        .await;
    upload.assert_status(409);
    assert_eq!(
        upload.json()["message"],
        format!(
            "You switched to {} in another tab. Reload the page to continue.",
            pair.b.name
        )
    );

    // Something that is not a company id at all is refused the same way.
    visit_from(&app, &device, Some("not-a-company"), "/people")
        .await
        .assert_status(409);

    // A page of B, and a typed address with no marker, are B's.
    visit_from(&app, &device, Some(&b), "/people")
        .await
        .assert_ok();
    visit_from(&app, &device, None, "/people").await.assert_ok();
    working_in(&app, &device, pair.b.name).await;

    // Signing out works from any tab.
    app.post("/logout")
        .with_cookies_from(&device)
        .header("X-Inertia", "true")
        .header("X-Recordant-Company", &a)
        .await
        .assert_redirect_to("/")
        .assert_guest();
    Ok(())
}

#[laravel::test]
async fn someone_working_in_a_company_that_is_suspended_moves_to_their_next_one(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let c = fixtures::company("Bago Hardware", "bago").await?;
    fixtures::member(c, pair.both.id, "Viewer").await?;
    let (device, secret) = signed_in(&app, &pair.both).await?;

    // Maria worked in C before A, so C is her next company after A.
    with_code(&app, &device, c, &right(&secret))
        .await
        .assert_redirect_to("/inbox");
    app.travel(30.seconds());
    with_code(&app, &device, pair.a.company, &right(&secret))
        .await
        .assert_redirect_to("/inbox");

    db::query!("SELECT console_set_company_status({pair.a.company}, 'suspended')")
        .select()
        .await?;

    // Her open tab of A reloads into C, without a second step, and says why.
    let a = pair.a.company.to_string();
    let moved = visit_from(&app, &device, Some(&a), "/inbox").await;
    moved.assert_status(409);
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_inertia()
        .equals("company", "Bago Hardware")
        .flash(
            "toast",
            format!("{} is suspended; you're now in Bago Hardware.", pair.a.name),
        );
    // The next sign-in starts in C too.
    assert_eq!(tenancy::company_ids_for(pair.both.id).await?[0], c);

    // A typed address after a suspension is moved the same way.
    app.travel(30.seconds());
    with_code(&app, &device, pair.b.company, &right(&secret))
        .await
        .assert_redirect_to("/inbox");
    db::query!("SELECT console_set_company_status({pair.b.company}, 'suspended')")
        .select()
        .await?;
    let typed = app.get("/people").with_cookies_from(&device).await;
    typed.assert_redirect_to("/inbox");
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_inertia()
        .equals("company", "Bago Hardware")
        .flash(
            "toast",
            format!("{} is suspended; you're now in Bago Hardware.", pair.b.name),
        );

    // With no active company left, pages say the account is suspended.
    db::query!("SELECT console_set_company_status({c}, 'suspended')")
        .select()
        .await?;
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_status(403)
        .assert_see(tenancy::SUSPENDED);
    Ok(())
}

/// The browser sends the switch from the switch page, which was drawn for
/// the old company. The switch reloads the whole app on the new company's
/// Inbox, rather than redirecting (which the browser would follow with the
/// old company's mark, and be refused as an old tab), and clears the
/// browser's history of the old company's pages.
#[laravel::test]
async fn a_switch_from_the_browser_reloads_the_app_in_the_new_company(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (device, secret) = signed_in(&app, &pair.both).await?;
    let version = app
        .get("/login")
        .await
        .assert_inertia()
        .page()
        .version
        .clone();
    let a = pair.a.company.to_string();

    let switched = app
        .post(switch(pair.b.company))
        .with_cookies_from(&device)
        .header("X-Inertia", "true")
        .header("X-Inertia-Version", &version)
        .header("X-Recordant-Company", &a)
        .form([("code", right(&secret).as_str())])
        .await;
    switched.assert_status(409);
    switched.assert_header("x-inertia-location", "/inbox");

    // The reload is a plain page load, so it carries no company mark.
    let page = app.get("/inbox").with_cookies_from(&device).await;
    let inbox = page.assert_inertia();
    inbox
        .equals("company", pair.b.name)
        .flash("toast", format!("You're now working in {}.", pair.b.name));
    assert!(
        inbox.page().clear_history,
        "the old company's pages stay in the history"
    );
    Ok(())
}

/// Someone removed from the company they work in moves to their next one;
/// the message does not call it suspended.
#[laravel::test]
async fn someone_removed_from_the_company_they_work_in_moves_to_their_next_one(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (device, _) = signed_in(&app, &pair.both).await?;
    working_in(&app, &device, pair.a.name).await;

    db::query!(
        "DELETE FROM memberships WHERE company_id = {pair.a.company} AND user_id = {pair.both.id}"
    )
    .update()
    .await?;

    let a = pair.a.company.to_string();
    visit_from(&app, &device, Some(&a), "/inbox")
        .await
        .assert_status(409);
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_inertia()
        .equals("company", pair.b.name)
        .flash("toast", format!("You're now in {}.", pair.b.name));
    Ok(())
}

/// Someone with only a passkey is told to use it, not that the code is
/// wrong, and nothing counts against them.
#[laravel::test]
async fn someone_with_only_a_passkey_is_sent_to_it(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let mut phone = Device::new();
    with_passkey(&pair.both, &mut phone).await?;
    let (device, secret) = signed_in(&app, &pair.both).await?;
    db::query!(
        "UPDATE users SET mfa_confirmed_at = NULL, mfa_secret = NULL WHERE id = {pair.both.id}"
    )
    .update()
    .await?;

    app.get(switch(pair.b.company))
        .with_cookies_from(&device)
        .await
        .assert_inertia()
        .equals("app", false)
        .equals("passkey", true);
    with_code(&app, &device, pair.b.company, &right(&secret))
        .await
        .assert_invalid_messages(&[(
            "code",
            "There's no authenticator app on your account. Use your passkey instead.",
        )]);
    working_in(&app, &device, pair.a.name).await;
    Ok(())
}

/// Refused passkeys count toward the lockout like wrong codes, and the one
/// that locks the address signs the session out.
#[laravel::test]
async fn refused_passkeys_count_toward_the_lockout_too(app: Application) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let b = pair.b.company;
    let mut phone = Device::new();
    with_passkey(&pair.both, &mut phone).await?;
    let (device, secret) = signed_in(&app, &pair.both).await?;

    for tries in [5, 4] {
        for _ in 0..tries {
            with_code(&app, &device, b, &wrong(&secret))
                .await
                .assert_invalid_messages(&[("code", WRONG_CODE)]);
        }
        app.travel(61.seconds());
    }

    // The tenth failure is a passkey answer with no ceremony behind it.
    let locked = with_passkey_answer(&app, &device, b, &serde_json::json!({})).await;
    locked.assert_redirect_to("/login").assert_guest();
    app.get("/inbox")
        .with_cookies_from(&device)
        .await
        .assert_redirect_to("/login");
    Ok(())
}

/// Switches and refused switch steps go to the app log with the person and
/// both companies, until the Security log takes them (W1.10, D-146).
#[laravel::test]
async fn switches_and_refused_steps_are_logged_with_the_person_and_both_companies(
    app: Application,
) -> laravel::Result<()> {
    let pair = look_alike::create().await?;
    let (a, b) = (pair.a.company, pair.b.company);
    let maria = pair.both.id;
    let (device, secret) = signed_in(&app, &pair.both).await?;
    working_in(&app, &device, pair.a.name).await;
    let (logs, _listening) = support::logs::capture();

    with_code(&app, &device, b, &wrong(&secret))
        .await
        .assert_invalid_messages(&[("code", WRONG_CODE)]);
    let refused = logs.with_message("switch step refused");
    assert_eq!(refused.len(), 1, "{:?}", logs.lines());
    assert!(
        refused[0].starts_with(&format!(
            "WARN switch step refused user_id={maria} from={a} to={b} ip="
        )),
        "{refused:?}"
    );
    assert!(logs.with_message("switched company").is_empty());

    with_code(&app, &device, b, &right(&secret))
        .await
        .assert_redirect_to("/inbox");
    assert_eq!(
        logs.with_message("switched company"),
        [format!(
            "INFO switched company user_id={maria} from={a} to={b}"
        )]
    );

    Ok(())
}
