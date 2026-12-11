//! W1.6 (F1.5, D-144): the passkey as the second step. After the password,
//! the browser asks for options, the device answers, and the answer must be
//! for this person's own passkey and this sign-in's challenge. A refused
//! passkey counts like a wrong code. Someone without a second step adds a
//! passkey (or an app) at their first sign-in; someone with one cannot add
//! another there, so the password alone never skips it.

mod support;

use app::lockout::LOCKED;
use app::models::User;
use app::passkeys;
use app::testing::{fixtures, reentered};
use app::{mfa, recovery};
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::passkey::Device;
use webauthn_rs::prelude::RegisterPublicKeyCredential;

/// Give `user` a passkey on `device` and recovery codes, as someone who
/// signed in before with a passkey.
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

/// The options the server gives the browser in this sign-in.
async fn options(app: &Application, step: &TestResponse) -> Value {
    app.post("/login/passkey/options")
        .with_cookies_from(step)
        .header("Accept", "application/json")
        .await
        .assert_ok()
        .json()
}

async fn answer(app: &Application, step: &TestResponse, credential: &Value) -> TestResponse {
    app.post("/login/passkey")
        .with_cookies_from(step)
        .from("/login/mfa")
        .form([("credential", credential.to_string())])
        .await
}

#[laravel::test]
async fn a_passkey_passes_the_second_step(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let mut phone = Device::new();
    with_passkey(&ana, &mut phone).await?;

    let step = password_step(&app, "ana@example.test").await;
    step.assert_redirect_to("/login/mfa").assert_guest();

    app.get("/login/mfa")
        .with_cookies_from(&step)
        .await
        .assert_inertia()
        .component("auth/MfaChallenge")
        .equals("passkey", true)
        .equals("app", false);

    let options = options(&app, &step).await;
    let allowed = options["publicKey"]["allowCredentials"]
        .as_array()
        .expect("her passkeys");
    assert_eq!(allowed.len(), 1);

    let credential = phone.authenticate(&options).await;
    answer(&app, &step, &credential)
        .await
        .assert_redirect_to("/inbox")
        .assert_authenticated_as(&ana);

    assert!(passkeys::of(ana.id).await?[0].last_used_at.is_some());

    Ok(())
}

#[laravel::test]
async fn the_passkey_step_needs_the_password_step(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let mut phone = Device::new();
    with_passkey(&ana, &mut phone).await?;

    app.post("/login/passkey/options").await.assert_status(403);
    app.post("/login/passkey")
        .form([("credential", "{}")])
        .await
        .assert_redirect_to("/login")
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn an_answer_is_checked_once(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let mut phone = Device::new();
    with_passkey(&ana, &mut phone).await?;

    let step = password_step(&app, "ana@example.test").await;
    let options = options(&app, &step).await;
    let credential = phone.authenticate(&options).await;

    // Anything sent first uses up the ceremony …
    answer(&app, &step, &Value::from("not an answer"))
        .await
        .assert_invalid(&["credential"])
        .assert_guest();
    // … so the right answer to it no longer passes.
    answer(&app, &step, &credential)
        .await
        .assert_invalid(&["credential"])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn another_persons_passkey_does_not_pass_my_step(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let ben = fixtures::user("Ben", "ben@example.test").await?;
    let mut anas_phone = Device::new();
    let mut bens_phone = Device::new();
    with_passkey(&ana, &mut anas_phone).await?;
    with_passkey(&ben, &mut bens_phone).await?;

    // Ben knows Ana's password. He answers her sign-in's challenge with his
    // own passkey, pointing the options at it.
    let step = password_step(&app, "ana@example.test").await;
    let mut options = options(&app, &step).await;
    let bens = &passkeys::of(ben.id).await?[0].passkey;
    options["publicKey"]["allowCredentials"] =
        serde_json::json!([{ "type": "public-key", "id": serde_json::to_value(bens.cred_id())? }]);
    let credential = bens_phone.authenticate(&options).await;

    answer(&app, &step, &credential)
        .await
        .assert_invalid(&["credential"])
        .assert_guest();
    assert!(passkeys::of(ben.id).await?[0].last_used_at.is_none());

    Ok(())
}

#[laravel::test]
async fn refused_passkeys_are_slowed_and_count_toward_the_lock(
    app: Application,
) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let mut phone = Device::new();
    with_passkey(&ana, &mut phone).await?;

    // Five refusals a minute; the sixth try is refused even when right.
    let step = password_step(&app, "ana@example.test").await;
    let right = phone.authenticate(&options(&app, &step).await).await;
    for _ in 0..5 {
        answer(&app, &step, &Value::from("not an answer"))
            .await
            .assert_invalid(&["credential"]);
    }
    answer(&app, &step, &right)
        .await
        .assert_status(429)
        .assert_guest();

    // Five more a minute later make ten: the address is locked, and a right
    // answer no longer passes.
    app.travel(61.seconds());
    let step = password_step(&app, "ana@example.test").await;
    let other_tab = password_step(&app, "ana@example.test").await;
    for _ in 0..5 {
        answer(&app, &step, &Value::from("not an answer"))
            .await
            .assert_invalid(&["credential"]);
    }
    answer(&app, &step, &right)
        .await
        .assert_invalid_messages(&[("code", LOCKED)])
        .assert_guest();
    // A locked address goes back to the start: no options either.
    app.post("/login/passkey/options")
        .with_cookies_from(&step)
        .header("Accept", "application/json")
        .await
        .assert_status(403);

    // A sign-in still open elsewhere gets no options for a locked address.
    let refused = app
        .post("/login/passkey/options")
        .with_cookies_from(&other_tab)
        .header("Accept", "application/json")
        .await;
    refused.assert_status(422);
    assert_eq!(refused.json()["errors"]["code"][0], LOCKED);

    Ok(())
}

#[laravel::test]
async fn the_challenge_page_offers_what_the_person_has(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    recovery::replace(&reentered(), ana.id).await?;
    let encrypted = mfa::encrypt(&mfa::new_secret())?;
    db::query!(
        "UPDATE users SET mfa_secret = {encrypted}, mfa_confirmed_at = now() WHERE id = {ana.id}"
    )
    .update()
    .await?;

    let step = password_step(&app, "ana@example.test").await;
    app.get("/login/mfa")
        .with_cookies_from(&step)
        .await
        .assert_inertia()
        .component("auth/MfaChallenge")
        .equals("passkey", false)
        .equals("app", true);
    app.post("/login/passkey/options")
        .with_cookies_from(&step)
        .await
        .assert_status(403);

    Ok(())
}

// The first sign-in: a first passkey.

async fn setup_options(app: &Application, step: &TestResponse) -> TestResponse {
    app.post("/mfa/setup/passkey/options")
        .with_cookies_from(step)
        .await
}

async fn add_first(
    app: &Application,
    step: &TestResponse,
    name: &str,
    credential: &Value,
) -> TestResponse {
    app.post("/mfa/setup/passkey")
        .with_cookies_from(step)
        .from("/mfa/setup")
        .form([
            ("name", name.to_owned()),
            ("credential", credential.to_string()),
        ])
        .await
}

#[laravel::test]
async fn a_first_passkey_passes_the_second_step(app: Application) -> laravel::Result<()> {
    let ben = fixtures::user("Ben", "ben@example.test").await?;
    let mut phone = Device::new();

    let step = password_step(&app, "ben@example.test").await;
    step.assert_redirect_to("/mfa/setup");

    let options = setup_options(&app, &step).await.assert_ok().json();
    let credential = phone.register(&options).await;

    // A name is needed; the ceremony waits for it.
    add_first(&app, &step, " \t\u{a0} ", &credential)
        .await
        .assert_invalid(&["name"])
        .assert_guest();
    assert_eq!(passkeys::count(ben.id).await?, 0);

    add_first(&app, &step, "Ben's phone", &credential)
        .await
        .assert_redirect_to("/mfa/recovery-codes")
        .assert_guest();
    let stored = passkeys::of(ben.id).await?;
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].name, "Ben's phone");

    app.post("/mfa/recovery-codes")
        .with_cookies_from(&step)
        .form([("saved", "1")])
        .await
        .assert_redirect_to("/inbox")
        .assert_authenticated_as(&ben);

    Ok(())
}

#[laravel::test]
async fn a_first_passkey_must_answer_this_sign_ins_ceremony(
    app: Application,
) -> laravel::Result<()> {
    let ben = fixtures::user("Ben", "ben@example.test").await?;
    let mut phone = Device::new();

    // An answer to options the server made for no sign-in.
    let (options, _) = passkeys::start_registration(&ben, &[])?;
    let credential = phone.register(&serde_json::to_value(&options)?).await;

    let step = password_step(&app, "ben@example.test").await;
    setup_options(&app, &step).await.assert_ok();
    add_first(&app, &step, "Phone", &credential)
        .await
        .assert_invalid(&["credential"])
        .assert_guest();
    assert_eq!(passkeys::count(ben.id).await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_second_step_cannot_be_skipped_by_setting_up_another(
    app: Application,
) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let mut phone = Device::new();
    with_passkey(&ana, &mut phone).await?;

    // Someone with Ana's password but not her phone.
    let step = password_step(&app, "ana@example.test").await;
    step.assert_redirect_to("/login/mfa");

    // No authenticator app can be set up in its place …
    app.get("/mfa/setup")
        .with_cookies_from(&step)
        .await
        .assert_redirect_to("/login/mfa");
    let secret = mfa::new_secret();
    let code = mfa::code_at(&secret, mfa::now())?;
    app.post("/mfa/setup")
        .with_cookies_from(&step)
        .form([("code", code.as_str())])
        .await
        .assert_redirect_to("/login/mfa")
        .assert_guest();

    // … and no passkey of their own.
    setup_options(&app, &step).await.assert_status(403);
    let mut theirs = Device::new();
    let (options, _) = passkeys::start_registration(&ana, &[])?;
    let credential = theirs.register(&serde_json::to_value(&options)?).await;
    add_first(&app, &step, "Mine now", &credential)
        .await
        .assert_redirect_to("/login/mfa")
        .assert_guest();

    let user = User::find(ana.id).await?.expect("Ana");
    assert!(user.mfa_secret.is_none());
    assert_eq!(passkeys::count(ana.id).await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_set_up_secret_from_before_the_passkey_does_not_work(
    app: Application,
) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;

    // The app setup page is open from before Ana added her passkey …
    let step = password_step(&app, "ana@example.test").await;
    let page = app.get("/mfa/setup").with_cookies_from(&step).await;
    let secret = page
        .assert_inertia()
        .prop("secret")
        .and_then(|value| value.as_str())
        .expect("the secret")
        .to_owned();

    let mut phone = Device::new();
    with_passkey(&ana, &mut phone).await?;

    // … and it no longer sets up an app in the passkey's place.
    let code = mfa::code_at(&secret, mfa::now())?;
    app.post("/mfa/setup")
        .with_cookies_from(&step)
        .form([("code", code.as_str())])
        .await
        .assert_redirect_to("/login/mfa")
        .assert_guest();
    assert!(User::find(ana.id).await?.expect("Ana").mfa_secret.is_none());

    Ok(())
}
