//! W15.8 (D-221): signing in with a Google or Microsoft account in place of
//! the password, and a company that requires it. The providers are the
//! framework's stand-ins; everything after them is ours. Company B is A's
//! look-alike, and Maria works in both.

mod support;

use app::http::handlers::single_sign_on::UNFINISHED;
use app::mail::AccountConnected;
use app::models::User;
use app::reentry::NEEDED;
use app::single_sign_on::{self, NOT_THAT_WAY, Provider, With};
use app::testing::{fixtures, reentered};
use app::{lockout, mfa, recovery, tenancy};
use laravel::auth::social::{self, SocialFake};
use laravel::db;
use laravel::http::client;
use laravel::mail;
use laravel::str::Ulid;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use support::folders::{Office, in_a, office};
use support::security::rows;
use support::switching::{right, switch, with_code, working_in};

/// An app with a client of both providers.
fn with_both() -> Application {
    app::testing::configure()
        .with_envs([
            ("GOOGLE_CLIENT_ID", "google-client"),
            ("GOOGLE_CLIENT_SECRET", "google-secret"),
            ("MICROSOFT_CLIENT_ID", "microsoft-client"),
            ("MICROSOFT_CLIENT_SECRET", "microsoft-secret"),
            ("GITHUB_CLIENT_ID", "github-client"),
            ("GITHUB_CLIENT_SECRET", "github-secret"),
        ])
        .create()
}

/// The office's Google Workspace domain.
const DOMAIN: &str = "delacruz.test";

fn google(id: &str, address: &str, domain: Option<&str>) -> SocialFake {
    social::fake().with(
        Provider::Google.named(),
        social::User::fake(id)
            .verified_email(address)
            .raw(json!({ "hd": domain })),
    )
}

/// Come back from `provider`.
async fn arrive(app: &Application, provider: &str) -> TestResponse {
    app.get(format!("/auth/{provider}/callback")).await
}

/// An authenticator app whose secret the test knows, with recovery codes.
async fn enrol(user: &User) -> laravel::Result<String> {
    recovery::replace(&reentered(), user.id).await?;
    let secret = mfa::new_secret();
    let encrypted = mfa::encrypt(&secret)?;
    db::query!(
        "UPDATE users SET mfa_secret = {encrypted}, mfa_confirmed_at = now(), mfa_last_step = NULL
         WHERE id = {user.id}"
    )
    .update()
    .await?;
    Ok(secret)
}

/// Come back from `provider` as `user` and give the second step.
async fn sign_in(app: &Application, user: &User, provider: &str) -> laravel::Result<TestResponse> {
    let secret = enrol(user).await?;
    let arrived = arrive(app, provider).await;
    arrived.assert_redirect_to("/login/mfa").assert_guest();
    let code = right(&secret);
    Ok(app
        .post("/login/mfa")
        .with_cookies_from(&arrived)
        .form([("code", code.as_str())])
        .await)
}

/// Sent back to the sign-in page, which says why.
async fn said(app: &Application, answer: &TestResponse, why: &str) {
    answer.assert_redirect_to("/login").assert_guest();
    app.get("/login")
        .with_cookies_from(answer)
        .await
        .assert_inertia()
        .component("auth/Login")
        .flash("refused", why);
}

async fn known() -> laravel::Result<Vec<(i64, String, String)>> {
    let rows = db::query!("SELECT user_id, provider, subject FROM sign_in_accounts ORDER BY 2, 3")
        .select()
        .await?;
    rows.iter()
        .map(|row| {
            Ok((
                row.try_get("user_id")?,
                row.try_get("provider")?,
                row.try_get("subject")?,
            ))
        })
        .collect()
}

async fn events() -> laravel::Result<Vec<(String, Option<i64>, Option<String>)>> {
    Ok(rows()
        .await?
        .into_iter()
        .map(|row| (row.event, row.actor, row.reason))
        .collect())
}

/// Have `company` require its people's accounts of `organisation`.
async fn requires(company: Ulid, organisation: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE companies SET sign_in_provider = 'google', sign_in_organisation = {organisation}
         WHERE id = {company}"
    )
    .update()
    .await?;
    Ok(())
}

async fn jose(office: &Office) -> laravel::Result<User> {
    User::find(office.jose.id)
        .await?
        .ok_or_else(|| laravel::Error::msg("no Jose"))
}

/// What people are told of `company` once it requires an account of
/// [`DOMAIN`].
fn asked(company: &str) -> String {
    format!("{company} asks everyone to sign in with Google, with an account of {DOMAIN}.")
}

#[laravel::test(app = with_both)]
async fn the_account_takes_the_place_of_the_password_alone(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let jose = jose(&office).await?;
    let sent = mail::fake();
    let _google = google("g-1", &jose.email.to_uppercase(), Some(DOMAIN));

    // The second step is asked for as after a password.
    let signed_in = sign_in(&app, &jose, "google").await?;
    signed_in
        .assert_redirect_to("/inbox")
        .assert_authenticated_as(&jose);
    working_in(&app, &signed_in, office.pair.a.name).await;
    assert_eq!(
        known().await?,
        [(jose.id, "google".to_owned(), "g-1".to_owned())]
    );
    sent.assert_queued_times::<AccountConnected>(1);
    sent.assert_queued_where::<AccountConnected>(|queued| {
        queued.has_to(&jose.email)
            && queued.mailable().provider == "Google"
            && queued.mailable().address == jose.email.to_lowercase()
    });

    // A dangerous action still asks for the password.
    let again = app
        .post("/account/recovery-codes")
        .with_cookies_from(&signed_in)
        .from("/account")
        .await;
    again.assert_invalid_messages(&[("reentry", NEEDED)]);

    // From now on it is known by its id, whatever its address says, and
    // nobody is told again.
    let _moved = google("g-1", "jose.new@example.test", Some(DOMAIN));
    sign_in(&app, &jose, "google")
        .await?
        .assert_authenticated_as(&jose);
    let _unconfirmed = social::fake().with(
        Provider::Google.named(),
        social::User::fake("g-1").unverified_email("x@example.test"),
    );
    sign_in(&app, &jose, "google")
        .await?
        .assert_authenticated_as(&jose);
    sent.assert_queued_times::<AccountConnected>(1);
    assert_eq!(known().await?.len(), 1);
    let log = events().await?;
    let accepted = (
        "sign_in.account_accepted.google".to_owned(),
        Some(jose.id),
        None,
    );
    assert_eq!(log.iter().filter(|row| **row == accepted).count(), 3);
    assert!(!log.iter().any(|row| row.0 == "sign_in.password_accepted"));
    Ok(())
}

/// Nothing is kept, and nobody is signed in, before the second step.
#[laravel::test(app = with_both)]
async fn nothing_is_kept_before_the_second_step(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let jose = jose(&office).await?;
    enrol(&jose).await?;
    let _google = google("g-1", &jose.email, Some(DOMAIN));
    let arrived = arrive(&app, "google").await;
    arrived.assert_redirect_to("/login/mfa").assert_guest();
    app.post("/login/mfa")
        .with_cookies_from(&arrived)
        .from("/login/mfa")
        .form([("code", "000000")])
        .await
        .assert_invalid(&["code"])
        .assert_guest();
    assert_eq!(known().await?, []);

    // Someone else's password in the same browser leaves nothing of it.
    let maria = &office.pair.both;
    let secret = enrol(maria).await?;
    let password = app
        .post("/login")
        .with_cookies_from(&arrived)
        .form([
            ("email", maria.email.as_str()),
            ("password", fixtures::PASSWORD),
        ])
        .await;
    let code = right(&secret);
    app.post("/login/mfa")
        .with_cookies_from(&password)
        .form([("code", code.as_str())])
        .await
        .assert_authenticated_as(maria);
    assert_eq!(known().await?, []);
    Ok(())
}

/// The provider could not, or someone wrote so in the address: they read that
/// it did not finish, and it is no fault of ours in the log (Q6).
#[laravel::test(app = with_both)]
async fn what_a_provider_could_not_do_is_said_on_the_sign_in_page(app: Application) {
    for provider in ["google", "microsoft"] {
        for error in ["server_error", "access_denied", "..%2F..%2Fetc%2Fpasswd"] {
            let answer = app
                .get(format!(
                    "/auth/{provider}/callback?error={error}&error_description=%3Cb%3E"
                ))
                .await;
            said(&app, &answer, UNFINISHED).await;
        }
    }

    // What it answers our server itself we have to know of: here our own
    // client secret no longer fits.
    let _http = client::fake().with(
        "oauth2.googleapis.com/*",
        client::response()
            .status(401)
            .json(json!({ "error": "invalid_client" })),
    );
    let begun = app.get("/auth/google/redirect").await;
    let to = begun
        .header("location")
        .expect("where Google is")
        .to_owned();
    let (_, state) = to.split_once("&state=").expect("a state");
    let state = state.split('&').next().expect("its value");
    app.get(format!("/auth/google/callback?code=x&state={state}"))
        .with_cookies_from(&begun)
        .await
        .assert_status(502)
        .assert_guest();
}

/// Between the two steps the account became someone else's: nobody is signed
/// in with it.
#[laravel::test(app = with_both)]
async fn an_account_given_to_someone_else_meanwhile_signs_nobody_in(
    app: Application,
) -> laravel::Result<()> {
    let office = office().await?;
    let jose = jose(&office).await?;
    let maria = &office.pair.both;
    let secret = enrol(&jose).await?;
    let sent = mail::fake();
    let _google = google("g-1", &jose.email, Some(DOMAIN));
    let arrived = arrive(&app, "google").await;
    db::query!("INSERT INTO sign_in_accounts (user_id, provider, subject) VALUES ({maria.id}, 'google', 'g-1')")
        .update()
        .await?;
    let code = right(&secret);
    let answer = app
        .post("/login/mfa")
        .with_cookies_from(&arrived)
        .form([("code", code.as_str())])
        .await;
    said(&app, &answer, UNFINISHED).await;
    assert_eq!(
        known().await?,
        [(maria.id, "google".to_owned(), "g-1".to_owned())]
    );
    sent.assert_queued_times::<AccountConnected>(0);
    Ok(())
}

/// What a browser signed in with before says nothing of a password now.
#[laravel::test(app = with_both)]
async fn a_password_forgets_an_account_from_before(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let maria = &office.pair.both;
    let secret = enrol(maria).await?;
    let password = app
        .post("/login")
        .with_session(json!({ "sign_in.with": { "provider": "google", "organisation": DOMAIN } }))
        .form([
            ("email", maria.email.as_str()),
            ("password", fixtures::PASSWORD),
        ])
        .await;
    let code = right(&secret);
    let signed_in = app
        .post("/login/mfa")
        .with_cookies_from(&password)
        .form([("code", code.as_str())])
        .await;
    signed_in.assert_authenticated_as(maria);
    requires(office.pair.a.company, DOMAIN).await?;
    working_in(&app, &signed_in, office.pair.b.name).await;
    Ok(())
}

#[laravel::test(app = with_both)]
async fn an_account_that_is_nobodys_here_signs_nobody_in(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let jose = jose(&office).await?;
    let maria = &office.pair.both;

    // An address the provider did not confirm proves nothing.
    let _unconfirmed = social::fake().with(
        Provider::Microsoft.named(),
        social::User::fake("m-1")
            .unverified_email(&jose.email)
            .raw(json!({ "tid": "4f2c" })),
    );
    let answer = arrive(&app, "microsoft").await;
    said(&app, &answer, "Microsoft does not confirm who has the address of this account now. Sign in with your password.").await;
    // Nor does a personal account made with an address of the office, by
    // whoever had that mailbox then.
    let _personal = google("g-8", &jose.email, None);
    let answer = arrive(&app, "google").await;
    said(&app, &answer, "Google does not confirm who has the address of this account now. Sign in with your password.").await;

    // Nobody is given an account by it.
    let _nobody = google("g-9", "nobody@example.test", Some("example.test"));
    let answer = arrive(&app, "google").await;
    said(&app, &answer, "There is no Recordant account with the address of this Google account. Ask your company's administrator to invite you.").await;
    let made: Option<i64> =
        db::query!("SELECT count(*) FROM users WHERE email = 'nobody@example.test'")
            .scalar()
            .await?;
    assert_eq!(made, Some(0));

    // Jose's address given to someone else there: another account.
    db::query!("INSERT INTO sign_in_accounts (user_id, provider, subject) VALUES ({jose.id}, 'google', 'g-1')")
        .update()
        .await?;
    let _another = google("g-2", &jose.email, Some(DOMAIN));
    let answer = arrive(&app, "google").await;
    said(&app, &answer, "You sign in to Recordant with another Google account. Remove that one on your Account page first.").await;
    // The other provider's is one more.
    let _microsoft = social::fake().with(
        Provider::Microsoft.named(),
        social::User::fake("m-1")
            .verified_email(&jose.email)
            .raw(json!({ "tid": "4f2c" })),
    );
    sign_in(&app, &jose, "microsoft")
        .await?
        .assert_authenticated_as(&jose);
    assert_eq!(
        known().await?[1],
        (jose.id, "microsoft".to_owned(), "4f2c:m-1".to_owned())
    );

    // They went back, or opened an old address.
    let _denied = social::fake().denied(Provider::Google.named());
    let answer = arrive(&app, "google").await;
    said(&app, &answer, UNFINISHED).await;

    let refused = |user: Option<i64>, provider: &str, reason: &str| {
        (
            format!("sign_in.account_refused.{provider}"),
            user,
            Some(reason.to_owned()),
        )
    };
    let log = events().await?;
    for row in [
        refused(None, "microsoft", "unconfirmed_address"),
        refused(None, "google", "no_account"),
        refused(Some(jose.id), "google", "another_account"),
    ] {
        assert!(log.contains(&row), "{row:?} in {log:?}");
    }
    assert_eq!(
        known()
            .await?
            .iter()
            .filter(|row| row.0 == maria.id)
            .count(),
        0
    );
    Ok(())
}

/// The same people are kept out as with a password.
#[laravel::test(app = with_both)]
async fn whoever_may_not_sign_in_is_refused(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let jose = jose(&office).await?;
    let a = office.pair.a.company;
    let _google = google("g-1", &jose.email, Some(DOMAIN));

    for _ in 0..10 {
        lockout::failed(&jose.email, "203.0.113.9").await?;
    }
    assert!(lockout::locked(&jose.email).await?);
    let answer = arrive(&app, "google").await;
    said(&app, &answer, lockout::LOCKED).await;
    app.travel(1.days());

    db::query!("UPDATE memberships SET deactivated_at = now(), deactivated_by = {office.pair.both.id} WHERE user_id = {jose.id}")
        .update()
        .await?;
    let answer = arrive(&app, "google").await;
    said(&app, &answer, tenancy::DEACTIVATED).await;
    db::query!("UPDATE memberships SET deactivated_at = NULL, deactivated_by = NULL WHERE user_id = {jose.id}")
        .update()
        .await?;
    db::query!("SELECT console_set_company_status({a}, 'suspended')")
        .select()
        .await?;
    let answer = arrive(&app, "google").await;
    said(&app, &answer, tenancy::SUSPENDED).await;

    let sam = fixtures::staff("Sam", "sam@recordant.test").await?;
    let _staff = google("g-3", &sam.email, Some("recordant.test"));
    let answer = arrive(&app, "google").await;
    said(&app, &answer, "Our staff sign in with their password.").await;
    let reasons: Vec<_> = events()
        .await?
        .into_iter()
        .filter_map(|row| row.2)
        .collect();
    for reason in ["locked", "deactivated", "company_suspended", "staff"] {
        assert!(reasons.iter().any(|one| one == reason), "{reason}");
    }
    assert_eq!(known().await?, []);
    Ok(())
}

/// The page offers the providers we have a client of, and an address of any
/// other is a 404, GitHub's too, which the framework knows.
#[laravel::test(app = with_both)]
async fn only_the_providers_we_have_are_offered(app: Application) -> laravel::Result<()> {
    let page = app.get("/login").await;
    page.assert_inertia()
        .equals("providers", json!(["google", "microsoft"]));
    let to = app.get("/auth/google/redirect").await;
    to.assert_redirect();
    let address = to.headers()["location"].to_str().expect("an address");
    assert!(address.starts_with("https://accounts.google.com/"));
    assert!(address.contains("prompt=select_account"), "{address}");
    for other in ["github", "other"] {
        for step in ["redirect", "callback"] {
            app.get(format!("/auth/{other}/{step}"))
                .await
                .assert_not_found();
        }
    }
    // An address of ours without a sign-in begun here.
    let answer = app.get("/auth/google/callback?code=x&state=y").await;
    said(&app, &answer, UNFINISHED).await;
    Ok(())
}

#[laravel::test]
async fn without_a_client_nothing_is_offered(app: Application) -> laravel::Result<()> {
    let page = app.get("/login").await;
    page.assert_inertia().equals("providers", json!([]));
    for step in ["redirect", "callback"] {
        app.get(format!("/auth/google/{step}"))
            .await
            .assert_not_found();
    }
    Ok(())
}

/// The acceptance: a company that requires it refuses a password.
#[laravel::test(app = with_both)]
async fn a_company_that_requires_it_refuses_a_password(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let jose = jose(&office).await?;
    let a = office.pair.a.company;
    requires(a, DOMAIN).await?;
    let why = asked(office.pair.a.name);

    // A wrong password says nothing of it.
    let password = async |typed: &str| {
        app.post("/login")
            .from("/login")
            .form([("email", jose.email.as_str()), ("password", typed)])
            .await
    };
    password("not it")
        .await
        .assert_invalid_messages(&[("email", "These credentials do not match our records.")]);
    password(fixtures::PASSWORD)
        .await
        .assert_invalid_messages(&[("email", &why)])
        .assert_guest();
    assert!(events().await?.contains(&(
        "sign_in.password_refused".to_owned(),
        Some(jose.id),
        Some("single_sign_on".to_owned())
    )));

    // Nor will an account of anywhere else do.
    let elsewhere = google("g-1", &jose.email, Some("other.test"));
    let answer = arrive(&app, "google").await;
    said(&app, &answer, &why).await;
    drop(elsewhere);
    let _microsoft = social::fake().with(
        Provider::Microsoft.named(),
        social::User::fake("m-1")
            .verified_email(&jose.email)
            .raw(json!({ "tid": DOMAIN })),
    );
    let answer = arrive(&app, "microsoft").await;
    said(&app, &answer, &why).await;
    assert_eq!(known().await?, []);

    // Nor a personal one that signed him in before.
    db::query!("INSERT INTO sign_in_accounts (user_id, provider, subject) VALUES ({jose.id}, 'google', 'g-0')")
        .update()
        .await?;
    let personal = google("g-0", "jose@gmail.com", None);
    let answer = arrive(&app, "google").await;
    said(&app, &answer, &why).await;
    drop(personal);
    db::query!("DELETE FROM sign_in_accounts").delete().await?;

    let _google = google("g-1", &jose.email, Some("DelaCruz.test"));
    let signed_in = sign_in(&app, &jose, "google").await?;
    working_in(&app, &signed_in, office.pair.a.name).await;
    Ok(())
}

/// It holds from the next click for those already in, and never for the
/// other company of someone who has two.
#[laravel::test(app = with_both)]
async fn it_holds_for_those_already_signed_in(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let jose = jose(&office).await?;
    let maria = &office.pair.both;
    let a = office.pair.a.company;
    let his = fixtures::sign_in(&app, &jose, fixtures::PASSWORD).await?;
    let (hers, secret) = support::switching::signed_in(&app, maria).await?;
    working_in(&app, &his, office.pair.a.name).await;
    working_in(&app, &hers, office.pair.a.name).await;

    requires(a, DOMAIN).await?;
    let why = asked(office.pair.a.name);
    let out = app.get("/inbox").with_cookies_from(&his).await;
    out.assert_redirect_to("/login").assert_guest();
    app.get("/login")
        .with_cookies_from(&out)
        .await
        .assert_inertia()
        .flash("status", &why);
    assert!(events().await?.contains(&(
        "session.ended".to_owned(),
        Some(jose.id),
        Some("single_sign_on".to_owned())
    )));

    // Maria goes on in her other company, told why, and cannot switch back.
    let moved = app.get("/folders").with_cookies_from(&hers).await;
    moved.assert_redirect_to("/inbox");
    let inbox = app.get("/inbox").with_cookies_from(&hers).await;
    inbox
        .assert_inertia()
        .equals("company", office.pair.b.name)
        .flash(
            "toast",
            format!("{why} You're now in {}.", office.pair.b.name),
        );
    app.get(switch(a))
        .with_cookies_from(&hers)
        .await
        .assert_inertia()
        .component("companies/Switch")
        .equals("asks", &why);
    with_code(&app, &hers, a, &right(&secret))
        .await
        .assert_invalid_messages(&[("code", &why)]);
    app.post(format!("{}/passkey/options", switch(a)))
        .with_cookies_from(&hers)
        .json(json!({}))
        .await
        .assert_invalid_messages(&[("credential", &why)]);
    working_in(&app, &hers, office.pair.b.name).await;
    // Her password still opens the other one alone.
    let again = fixtures::sign_in(&app, maria, fixtures::PASSWORD).await?;
    working_in(&app, &again, office.pair.b.name).await;

    // With the account she reaches both.
    let _google = google("g-m", &maria.email, Some(DOMAIN));
    let secret = enrol(maria).await?;
    let arrived = arrive(&app, "google").await;
    let code = right(&secret);
    let with_google = app
        .post("/login/mfa")
        .with_cookies_from(&arrived)
        .form([("code", code.as_str())])
        .await;
    working_in(&app, &with_google, office.pair.b.name).await;
    app.travel(1.minutes());
    with_code(&app, &with_google, a, &right(&secret)).await;
    working_in(&app, &with_google, office.pair.a.name).await;
    Ok(())
}

/// Even without the page's own check nothing opens the company: the guard
/// itself leaves it out.
#[laravel::test]
async fn no_other_session_works_in_the_company(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    requires(a, DOMAIN).await?;
    let session = |with: Value| json!({ "company_id": a.to_string(), "sign_in.with": with });
    let here = json!({ "provider": "google", "organisation": DOMAIN });
    app.get("/inbox")
        .acting_as(&office.jose)
        .with_session(session(here.clone()))
        .await
        .assert_ok();
    for less in [
        json!(null),
        json!({ "provider": "google", "organisation": null }),
        json!({ "provider": "google", "organisation": "other.test" }),
        json!({ "provider": "microsoft", "organisation": DOMAIN }),
    ] {
        app.get("/inbox")
            .acting_as(&office.jose)
            .with_session(session(less))
            .await
            .assert_redirect_to("/login");
    }
    // Maria used A last, and her session names no company yet: it is B.
    let maria = &office.pair.both;
    db::query!(
        "UPDATE memberships SET last_used_at = now() WHERE user_id = {maria.id} AND company_id = {a}"
    )
    .update()
    .await?;
    for (with, company) in [(json!(null), &office.pair.b), (here, &office.pair.a)] {
        app.get("/inbox")
            .acting_as(maria)
            .with_session(json!({ "sign_in.with": with }))
            .await
            .assert_inertia()
            .equals("company", company.name);
    }
    // One that names company A is taken to B.
    app.get("/uploads/recent")
        .acting_as(maria)
        .with_session(in_a(&office))
        .await;
    assert_eq!(
        tenancy::shut_to(maria.id, None).await?,
        None,
        "she has another"
    );
    assert_eq!(
        tenancy::shut_to(office.jose.id, None).await?,
        Some(asked(office.pair.a.name))
    );
    Ok(())
}

/// The details of each entry of `action`.
async fn entries(company: Ulid, action: &str) -> laravel::Result<Vec<Value>> {
    let rows = db::query!(
        "SELECT p.payload::text AS payload
         FROM activity_log l JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
         WHERE l.company_id = {company} AND l.action = {action} ORDER BY l.id"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            let payload: String = row.try_get("payload")?;
            Ok(serde_json::from_str(&payload).expect("json"))
        })
        .collect()
}

#[laravel::test(app = with_both)]
async fn an_admin_requires_what_they_signed_in_with(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let maria = &office.pair.both;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let now = laravel::now().timestamp().as_second();
    let session = |with: Value| json!({ "company_id": a.to_string(), "reentry.confirmed_at": now, "sign_in.with": with });
    let here = json!({ "provider": "google", "organisation": DOMAIN });
    let ask = async |who: &User, session: Value, required: bool| {
        app.post("/company-settings/sign-in")
            .from("/company-settings")
            .acting_as(who)
            .with_session(session)
            .json(json!({ "required": required }))
            .await
    };
    let state = async || {
        let row = db::query!(
            "SELECT sign_in_provider || ' ' || sign_in_organisation AS said FROM companies WHERE id = {a}"
        )
        .scalar::<Option<String>>()
        .await?;
        Ok::<_, laravel::Error>(row.flatten())
    };

    // Not with a password, and not with a personal account.
    for less in [
        json!(null),
        json!({ "provider": "google", "organisation": null }),
    ] {
        ask(maria, session(less), true)
            .await
            .assert_invalid_messages(&[("required", NOT_THAT_WAY)]);
    }
    ask(&office.jose, session(here.clone()), true)
        .await
        .assert_forbidden();
    let mut stale = session(here.clone());
    stale["reentry.confirmed_at"] = json!(now - 601);
    ask(maria, stale, true)
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    assert_eq!(state().await?, None);

    ask(maria, session(here.clone()), true)
        .await
        .assert_redirect_to("/company-settings");
    assert_eq!(state().await?, Some(format!("google {DOMAIN}")));
    let page = app
        .get("/company-settings")
        .acting_as(maria)
        .with_session(session(here.clone()))
        .await;
    page.assert_inertia()
        .equals("settings.sign_in_provider", "google")
        .equals("settings.sign_in_organisation", DOMAIN)
        .equals("signed_in_with", &here)
        .equals("sign_in_accounts", true);
    // Again is no change, and it can be taken back.
    ask(maria, session(here.clone()), true).await;
    ask(maria, session(here.clone()), false).await;
    assert_eq!(state().await?, None);
    assert_eq!(
        entries(a, "company.sign_in_changed").await?,
        [
            json!({ "old": null, "new": here }),
            json!({ "old": here, "new": null })
        ]
    );
    assert_eq!(
        entries(b, "company.sign_in_changed").await?,
        [] as [Value; 0]
    );
    let others: Option<i64> =
        db::query!("SELECT count(*) FROM companies WHERE sign_in_provider IS NOT NULL")
            .scalar()
            .await?;
    assert_eq!(others, Some(0));
    Ok(())
}

/// Its accounts there are gone, and with them every way in: we lift it for an
/// admin who asks, and the company reads who and why.
#[laravel::test]
async fn we_lift_it_for_an_admin_who_cannot_get_in(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    let maria = &office.pair.both;
    let lift = async |company: &str, who: &str, why: &str| {
        app.command_args(["company:allow-passwords", company, who, why])
            .await
    };
    let id = a.to_string();
    lift(&id, &maria.email, "Moved to Microsoft")
        .await
        .assert_exit_code(1)
        .assert_error_output_contains("does not require Google or Microsoft");
    requires(a, DOMAIN).await?;
    requires(b, DOMAIN).await?;
    for (company, who, why, said) in [
        (
            "01KC0000000000000000000000",
            &maria.email,
            "Why",
            "No company",
        ),
        (id.as_str(), &maria.email, "  ", "Say why"),
        (id.as_str(), &office.jose.email, "Why", "No active admin"),
    ] {
        lift(company, who, why)
            .await
            .assert_exit_code(1)
            .assert_error_output_contains(said);
    }
    let required = async || {
        let rows = db::query!("SELECT id FROM companies WHERE sign_in_provider IS NOT NULL")
            .select()
            .await?;
        rows.iter()
            .map(|row| row.try_get::<Ulid>("id"))
            .collect::<laravel::Result<Vec<_>>>()
    };
    assert_eq!(required().await?.len(), 2);

    lift(&id, &maria.email.to_uppercase(), " Moved to Microsoft ")
        .await
        .assert_exit_code(0)
        .assert_error_output_contains(office.pair.a.name);
    assert_eq!(required().await?, [b]);
    let entry = json!({
        "old": { "provider": "google", "organisation": DOMAIN },
        "user_id": maria.id,
        "reason": "Moved to Microsoft",
    });
    assert_eq!(entries(a, "company.passwords_allowed").await?, [entry]);
    let row = rows()
        .await?
        .into_iter()
        .find(|row| row.event == "company.passwords_allowed")
        .expect("a row");
    assert_eq!((row.actor, row.company), (None, Some(a)));
    // Jose's password is enough again.
    fixtures::sign_in(&app, &office.jose, fixtures::PASSWORD).await?;
    Ok(())
}

/// The function asks for the ability itself, whoever calls it.
#[laravel::test]
async fn only_an_admin_requires_it(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let with = With {
        provider: Provider::Google,
        organisation: Some(DOMAIN.to_owned()),
    };
    let a = office.pair.a.company;
    let refused = single_sign_on::require(&reentered(), a, office.jose.id, Some(with), true).await;
    assert_eq!(refused.expect_err("refused").status().as_u16(), 403);
    Ok(())
}

/// A new person joins with the password an invitation asks for, and is then
/// told how to come in.
#[laravel::test(app = with_both)]
async fn a_new_person_is_told_how_to_sign_in(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let a = office.pair.a.company;
    requires(a, DOMAIN).await?;
    let lea = fixtures::user("Lea Tan", "lea@delacruz.test").await?;
    let secret = enrol(&lea).await?;
    // Her first step was passed before she belonged anywhere.
    let password = app
        .post("/login")
        .form([
            ("email", lea.email.as_str()),
            ("password", fixtures::PASSWORD),
        ])
        .await;
    fixtures::member(a, lea.id, "Staff").await?;
    let code = right(&secret);
    let answer = app
        .post("/login/mfa")
        .with_cookies_from(&password)
        .form([("code", code.as_str())])
        .await;
    said(&app, &answer, &asked(office.pair.a.name)).await;
    Ok(())
}

#[laravel::test(app = with_both)]
async fn an_account_is_removed_behind_the_password(app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let jose = jose(&office).await?;
    let maria = &office.pair.both;
    for (user, subject) in [(jose.id, "g-1"), (maria.id, "g-2")] {
        db::query!("INSERT INTO sign_in_accounts (user_id, provider, subject) VALUES ({user}, 'google', {subject})")
            .update()
            .await?;
    }
    let remove = async |provider: &str, session: Value| {
        app.delete(format!("/account/sign-in/{provider}"))
            .from("/account")
            .acting_as(&jose)
            .with_session(session)
            .await
    };
    let page = app
        .get("/account")
        .acting_as(&jose)
        .with_session(in_a(&office))
        .await;
    page.assert_inertia()
        .equals("sign_in_accounts.0.provider", "google")
        .missing("sign_in_accounts.1");

    remove("google", in_a(&office))
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    let proved = json!({
        "company_id": office.pair.a.company.to_string(),
        "reentry.confirmed_at": laravel::now().timestamp().as_second(),
    });
    for none in ["microsoft", "other"] {
        remove(none, proved.clone()).await.assert_not_found();
    }
    assert_eq!(known().await?.len(), 2);
    remove("google", proved)
        .await
        .assert_redirect_to("/account");
    assert_eq!(
        known().await?,
        [(maria.id, "google".to_owned(), "g-2".to_owned())]
    );
    assert!(events().await?.contains(&(
        "sign_in.account_removed.google".to_owned(),
        Some(jose.id),
        None
    )));
    Ok(())
}

/// As the app role: inside a company only its members' accounts are there,
/// and no company changes another's requirement.
#[laravel::test]
async fn accounts_and_requirements_keep_to_their_company(_app: Application) -> laravel::Result<()> {
    let office = office().await?;
    let (a, b) = (office.pair.a.company, office.pair.b.company);
    db::query!("INSERT INTO sign_in_accounts (user_id, provider, subject) VALUES ({office.jose.id}, 'google', 'g-1')")
        .update()
        .await?;
    for (company, sees) in [(a, 1), (b, 0)] {
        let seen: Option<i64> = tenancy::within(company, async |tx| {
            db::query!(tx, "SELECT count(*) FROM sign_in_accounts")
                .scalar()
                .await
        })
        .await?;
        assert_eq!(seen, Some(sees));
        let changed = tenancy::within(company, async |tx| {
            db::query!(
                tx,
                "UPDATE companies SET sign_in_provider = 'google', sign_in_organisation = 'x' WHERE id = {a}"
            )
            .update()
            .await
        })
        .await?;
        assert_eq!(changed, u64::from(company == a));
    }
    // Half a requirement is none, and the database refuses it.
    let half = db::transaction(async |tx| {
        db::query!(
            tx,
            "UPDATE companies SET sign_in_organisation = NULL WHERE id = {a}"
        )
        .update()
        .await
    })
    .await;
    assert!(
        half.expect_err("refused")
            .to_string()
            .contains("companies_sign_in_is_whole")
    );
    Ok(())
}
