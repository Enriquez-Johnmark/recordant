//! W1.6 (F1.5, D-144): passkeys and the app on the Account page. A person
//! adds a passkey under a name, removes one, or removes their app, each
//! behind a password re-entry (D-143). Someone else's passkey is a 404. The
//! last way to finish signing in cannot be removed; recovery codes don't
//! count, because they run out.

mod support;

use app::http::handlers::passkeys::LAST_WAY_IN;
use app::models::User;
use app::passkeys;
use app::reentry::NEEDED;
use app::testing::{fixtures, reentered};
use app::{mfa, recovery};
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::passkey::Device;
use webauthn_rs::prelude::RegisterPublicKeyCredential;

/// Give `user` an app and recovery codes; return the app's secret.
async fn with_app(user: &User) -> laravel::Result<String> {
    let secret = mfa::new_secret();
    let encrypted = mfa::encrypt(&secret)?;
    db::query!(
        "UPDATE users SET mfa_secret = {encrypted}, mfa_confirmed_at = now(), mfa_last_step = NULL
         WHERE id = {user.id}"
    )
    .update()
    .await?;
    recovery::replace(&reentered(), user.id).await?;
    Ok(secret)
}

/// Give `user` a passkey on `device` and recovery codes.
async fn with_passkey(user: &User, device: &mut Device) -> laravel::Result<()> {
    let (options, state) = passkeys::start_registration(user, &[])?;
    let answer = device.register(&serde_json::to_value(&options)?).await;
    let answer: RegisterPublicKeyCredential = serde_json::from_value(answer)?;
    let passkey = passkeys::finish_registration(&answer, &state)
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    passkeys::store(user.id, "Phone", &passkey).await?;
    recovery::replace(&reentered(), user.id).await?;
    Ok(())
}

async fn password_step(app: &Application, email: &str) -> TestResponse {
    app.post("/login")
        .form([("email", email), ("password", fixtures::PASSWORD)])
        .await
}

/// Sign in with the password and a code from `secret`.
async fn sign_in_with_app(app: &Application, email: &str, secret: &str) -> TestResponse {
    let step = password_step(app, email).await;
    let code = mfa::code_at(secret, mfa::now()).expect("a code");
    let done = app
        .post("/login/mfa")
        .with_cookies_from(&step)
        .form([("code", code.as_str())])
        .await;
    done.assert_redirect_to("/inbox");
    done
}

/// Sign in with the password and a passkey on `device`.
async fn sign_in_with_passkey(app: &Application, email: &str, device: &mut Device) -> TestResponse {
    let step = password_step(app, email).await;
    let options = app
        .post("/login/passkey/options")
        .with_cookies_from(&step)
        .header("Accept", "application/json")
        .await
        .assert_ok()
        .json();
    let credential = device.authenticate(&options).await;
    let done = app
        .post("/login/passkey")
        .with_cookies_from(&step)
        .form([("credential", credential.to_string())])
        .await;
    done.assert_redirect_to("/inbox");
    done
}

/// Options for another passkey, asked for on the Account page.
async fn new_options(app: &Application, device: &TestResponse) -> TestResponse {
    app.post("/account/passkeys/options")
        .with_cookies_from(device)
        .header("Accept", "application/json")
        .await
}

async fn add(
    app: &Application,
    device: &TestResponse,
    name: &str,
    credential: &Value,
) -> TestResponse {
    app.post("/account/passkeys")
        .with_cookies_from(device)
        .from("/account")
        .form([
            ("name", name.to_owned()),
            ("credential", credential.to_string()),
        ])
        .await
}

async fn remove(app: &Application, device: &TestResponse, id: &str) -> TestResponse {
    app.delete(format!("/account/passkeys/{id}"))
        .with_cookies_from(device)
        .from("/account")
        .await
}

async fn remove_app(app: &Application, device: &TestResponse) -> TestResponse {
    app.delete("/account/authenticator")
        .with_cookies_from(device)
        .from("/account")
        .await
}

async fn has_app(user: &User) -> laravel::Result<bool> {
    let has: Option<bool> =
        db::query!("SELECT mfa_secret IS NOT NULL FROM users WHERE id = {user.id}")
            .scalar()
            .await?;
    Ok(has == Some(true))
}

/// The names of the passkeys the Account page lists.
fn listed(page: &TestResponse) -> Vec<String> {
    page.assert_inertia()
        .prop("two_step")
        .and_then(|two_step| two_step.get("passkeys").cloned())
        .and_then(|passkeys| passkeys.as_array().cloned())
        .expect("a passkeys list")
        .iter()
        .map(|passkey| passkey["name"].as_str().expect("a name").to_owned())
        .collect()
}

#[laravel::test]
async fn a_passkey_added_on_the_account_page_signs_in(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let ben = fixtures::user("Ben", "ben@example.test").await?;
    let secret = with_app(&ana).await?;
    let bens = with_app(&ben).await?;
    let device = sign_in_with_app(&app, "ana@example.test", &secret).await;

    let options = new_options(&app, &device).await.assert_ok().json();
    let mut laptop = Device::new();
    let credential = laptop.register(&options).await;
    add(&app, &device, "  Work laptop ", &credential)
        .await
        .assert_redirect_to("/account")
        .assert_valid(&[]);

    let page = app.get("/account").with_cookies_from(&device).await;
    assert_eq!(listed(&page), ["Work laptop"]);
    page.assert_inertia()
        .flash("status", "Your passkey was added.");
    assert_eq!(passkeys::count(ben.id).await?, 0);
    let bens_device = sign_in_with_app(&app, "ben@example.test", &bens).await;
    let bens_page = app.get("/account").with_cookies_from(&bens_device).await;
    assert!(
        listed(&bens_page).is_empty(),
        "Ben's page lists none of hers"
    );

    // She can now finish signing in with it, and the page shows when.
    let again = sign_in_with_passkey(&app, "ana@example.test", &mut laptop).await;
    let page = app.get("/account").with_cookies_from(&again).await;
    let two_step = page
        .assert_inertia()
        .prop("two_step")
        .cloned()
        .expect("two_step");
    assert!(two_step["passkeys"][0]["last_used_at"].is_string());

    // Another passkey's options leave out the one she has, so the laptop
    // is not asked for a second.
    let options = new_options(&app, &again).await.assert_ok().json();
    let excluded = options["publicKey"]["excludeCredentials"]
        .as_array()
        .expect("her passkeys");
    assert_eq!(excluded.len(), 1);

    Ok(())
}

#[laravel::test]
async fn adding_a_passkey_needs_a_reentry(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let secret = with_app(&ana).await?;
    let device = sign_in_with_app(&app, "ana@example.test", &secret).await;
    let mut laptop = Device::new();

    // Started inside the ten minutes, finished after them.
    let options = new_options(&app, &device).await.assert_ok().json();
    let credential = laptop.register(&options).await;
    app.travel(11.minutes());
    add(&app, &device, "Laptop", &credential)
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);

    // Not started at all.
    new_options(&app, &device)
        .await
        .assert_status(422)
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    assert_eq!(passkeys::count(ana.id).await?, 0);

    Ok(())
}

#[laravel::test]
async fn only_an_answer_to_this_devices_options_is_added(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let secret = with_app(&ana).await?;
    let laptop_session = sign_in_with_app(&app, "ana@example.test", &secret).await;
    app.travel(31.seconds());
    let phone_session = sign_in_with_app(&app, "ana@example.test", &secret).await;
    let mut laptop = Device::new();

    // The answer belongs to the laptop's session, so the phone's session,
    // which asked for no options, cannot keep it.
    let options = new_options(&app, &laptop_session).await.assert_ok().json();
    let credential = laptop.register(&options).await;
    add(&app, &phone_session, "Laptop", &credential)
        .await
        .assert_invalid(&["credential"]);

    // Anything sent first uses up the laptop's ceremony, so the right
    // answer to it no longer counts.
    add(
        &app,
        &laptop_session,
        "Laptop",
        &Value::from("not an answer"),
    )
    .await
    .assert_invalid_messages(&[("credential", "couldn't be added")]);
    add(&app, &laptop_session, "Laptop", &credential)
        .await
        .assert_invalid(&["credential"]);
    assert_eq!(passkeys::count(ana.id).await?, 0);

    // A name is needed, and a short one.
    let options = new_options(&app, &laptop_session).await.assert_ok().json();
    let credential = laptop.register(&options).await;
    add(&app, &laptop_session, " ", &credential)
        .await
        .assert_invalid(&["name"]);
    add(&app, &laptop_session, &"x".repeat(61), &credential)
        .await
        .assert_invalid(&["name"]);
    assert_eq!(passkeys::count(ana.id).await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_person_removes_their_own_passkey_only(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let ben = fixtures::user("Ben", "ben@example.test").await?;
    let secret = with_app(&ana).await?;
    let mut anas_phone = Device::new();
    let mut bens_phone = Device::new();
    with_passkey(&ana, &mut anas_phone).await?;
    with_passkey(&ben, &mut bens_phone).await?;
    let hers = passkeys::of(ana.id).await?[0].id.to_string();
    let his = passkeys::of(ben.id).await?[0].id.to_string();
    let device = sign_in_with_app(&app, "ana@example.test", &secret).await;

    // Ben's passkey is a 404 to her, like one that does not exist.
    remove(&app, &device, &his).await.assert_status(404);
    remove(&app, &device, "01JZZZZZZZZZZZZZZZZZZZZZZZ")
        .await
        .assert_status(404);
    remove(&app, &device, "not-an-id").await.assert_status(404);
    assert_eq!(passkeys::count(ben.id).await?, 1);

    remove(&app, &device, &hers)
        .await
        .assert_redirect_to("/account")
        .assert_valid(&[]);
    app.get("/account")
        .with_cookies_from(&device)
        .await
        .assert_inertia()
        .flash(
            "status",
            "The passkey was removed. It no longer signs you in.",
        );
    assert_eq!(passkeys::count(ana.id).await?, 0);

    // It no longer finishes her sign-in: the step offers only the app.
    let step = password_step(&app, "ana@example.test").await;
    app.get("/login/mfa")
        .with_cookies_from(&step)
        .await
        .assert_inertia()
        .equals("passkey", false)
        .equals("app", true);

    Ok(())
}

#[laravel::test]
async fn removing_needs_a_reentry(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let secret = with_app(&ana).await?;
    let mut phone = Device::new();
    with_passkey(&ana, &mut phone).await?;
    let hers = passkeys::of(ana.id).await?[0].id.to_string();
    let device = sign_in_with_app(&app, "ana@example.test", &secret).await;

    app.travel(11.minutes());
    remove(&app, &device, &hers)
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    remove_app(&app, &device)
        .await
        .assert_invalid_messages(&[("reentry", NEEDED)]);
    assert_eq!(passkeys::count(ana.id).await?, 1);
    assert!(has_app(&ana).await?);

    Ok(())
}

#[laravel::test]
async fn the_app_goes_when_a_passkey_stays(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let ben = fixtures::user("Ben", "ben@example.test").await?;
    let secret = with_app(&ana).await?;
    with_app(&ben).await?;
    let mut phone = Device::new();
    with_passkey(&ana, &mut phone).await?;
    let device = sign_in_with_app(&app, "ana@example.test", &secret).await;

    remove_app(&app, &device)
        .await
        .assert_redirect_to("/account")
        .assert_valid(&[]);
    let page = app.get("/account").with_cookies_from(&device).await;
    page.assert_inertia()
        .equals("two_step.app_since", Value::Null)
        .flash(
            "status",
            "Your authenticator app was removed. Its codes no longer work.",
        );
    assert!(!has_app(&ana).await?);
    assert!(has_app(&ben).await?, "Ben's app is untouched");

    // Its codes no longer finish her sign-in; the passkey does.
    app.travel(31.seconds());
    let step = password_step(&app, "ana@example.test").await;
    app.get("/login/mfa")
        .with_cookies_from(&step)
        .await
        .assert_inertia()
        .equals("passkey", true)
        .equals("app", false);
    app.post("/login/mfa")
        .with_cookies_from(&step)
        .from("/login/mfa")
        .form([("code", mfa::code_at(&secret, mfa::now())?.as_str())])
        .await
        .assert_guest();
    sign_in_with_passkey(&app, "ana@example.test", &mut phone).await;

    // With no app, removing it again changes nothing.
    remove_app(&app, &device)
        .await
        .assert_redirect_to("/account")
        .assert_valid(&[]);
    assert_eq!(passkeys::count(ana.id).await?, 1);

    Ok(())
}

#[laravel::test]
async fn the_last_way_in_stays(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let ben = fixtures::user("Ben", "ben@example.test").await?;

    // Ana has only the app; her recovery codes don't count.
    let secret = with_app(&ana).await?;
    let device = sign_in_with_app(&app, "ana@example.test", &secret).await;
    remove_app(&app, &device)
        .await
        .assert_invalid_messages(&[("app", LAST_WAY_IN)]);
    assert!(has_app(&ana).await?);

    // Ben has only a passkey.
    let mut phone = Device::new();
    with_passkey(&ben, &mut phone).await?;
    let his = passkeys::of(ben.id).await?[0].id.to_string();
    let device = sign_in_with_passkey(&app, "ben@example.test", &mut phone).await;
    remove(&app, &device, &his)
        .await
        .assert_invalid_messages(&[("passkey", LAST_WAY_IN)]);
    assert_eq!(passkeys::count(ben.id).await?, 1);

    // Once he sets up an app, the passkey can go.
    app.post("/account/authenticator")
        .with_cookies_from(&device)
        .from("/account")
        .await
        .assert_redirect_to("/account")
        .assert_valid(&[]);
    let page = app.get("/account").with_cookies_from(&device).await;
    let new = page.assert_inertia().prop("new_app").expect("a new app")["secret"]
        .as_str()
        .expect("its secret")
        .to_owned();
    app.post("/account/authenticator/confirm")
        .with_cookies_from(&device)
        .from("/account")
        .form([("code", mfa::code_at(&new, mfa::now())?.as_str())])
        .await
        .assert_redirect_to("/account")
        .assert_valid(&[]);
    app.get("/account")
        .with_cookies_from(&device)
        .await
        .assert_inertia()
        .flash("status", "Your authenticator app is set up.");
    remove(&app, &device, &his)
        .await
        .assert_redirect_to("/account")
        .assert_valid(&[]);
    assert_eq!(passkeys::count(ben.id).await?, 0);

    Ok(())
}
