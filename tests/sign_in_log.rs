//! W1.10 (D-148): sign-in in our Security log. Each password and each
//! second step, right or wrong, the lock, the sign-in itself and the
//! sign-out are rows, with the person (never the address typed), the reason,
//! the IP address and the device. No session starts without its row.

mod support;

use app::models::User;
use app::testing::fixtures;
use app::{mfa, passkeys, recovery};
use laravel::db;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::passkey::Device;
use support::security::{CHROME, CHROME_ON_WINDOWS, Stored, rows};
use webauthn_rs::prelude::RegisterPublicKeyCredential;

const WRONG: &str = "not the password";

/// A row of a sign-in from Chrome at 203.0.113.`host`: sign-in rows name no
/// company, since none is chosen yet.
fn row(event: &str, actor: Option<i64>, reason: Option<&str>, host: u8) -> Stored {
    Stored {
        event: event.to_owned(),
        actor,
        subject_user: None,
        company: None,
        other_company: None,
        reason: reason.map(str::to_owned),
        ip: Some(format!("203.0.113.{host}")),
        device: Some(CHROME.to_owned()),
    }
}

async fn sorted(mut expected: Vec<Stored>) -> laravel::Result<()> {
    expected.sort();
    assert_eq!(rows().await?, expected);
    Ok(())
}

/// A password attempt from Chrome at 203.0.113.`host`.
async fn password(app: &Application, email: &str, password: &str, host: u8) -> TestResponse {
    app.post("/login")
        .from("/login")
        .with_ip([203, 0, 113, host])
        .header("user-agent", CHROME_ON_WINDOWS)
        .form([("email", email), ("password", password)])
        .await
}

/// A second-step form, sent on from the password step's session.
async fn second_step(
    app: &Application,
    step: &TestResponse,
    path: &str,
    field: (&str, &str),
) -> TestResponse {
    app.post(path)
        .from("/login/mfa")
        .with_cookies_from(step)
        .with_ip([203, 0, 113, 7])
        .header("user-agent", CHROME_ON_WINDOWS)
        .form([field])
        .await
}

/// Give `user` an authenticator app and recovery codes; return the app's
/// secret and the codes.
async fn with_app(user: &User) -> laravel::Result<(String, Vec<String>)> {
    let secret = mfa::new_secret();
    let encrypted = mfa::encrypt(&secret)?;
    db::query!(
        "UPDATE users SET mfa_secret = {encrypted}, mfa_confirmed_at = now() WHERE id = {user.id}"
    )
    .update()
    .await?;
    let codes = recovery::replace(&app::testing::reentered(), user.id).await?;
    Ok((secret, codes))
}

/// Rosa works for two companies; sign-in rows name neither.
async fn rosa() -> laravel::Result<User> {
    let luzon = fixtures::company("Luzon Freight", "luzon").await?;
    let visayas = fixtures::company("Visayas Freight", "visayas").await?;
    let rosa = fixtures::user("Rosa", "rosa@luzon.test").await?;
    fixtures::member(luzon, rosa.id, "Admin").await?;
    fixtures::member(visayas, rosa.id, "Viewer").await?;
    Ok(rosa)
}

#[laravel::test]
async fn a_sign_in_with_an_app_code_and_its_sign_out_are_logged(
    app: Application,
) -> laravel::Result<()> {
    let rosa = rosa().await?;
    let (secret, _) = with_app(&rosa).await?;

    // A wrong password for her, and one for an address with no account.
    password(&app, "rosa@luzon.test", WRONG, 7)
        .await
        .assert_invalid(&["email"]);
    password(&app, "nobody@luzon.test", WRONG, 7)
        .await
        .assert_invalid(&["email"]);

    let step = password(&app, "ROSA@luzon.test", fixtures::PASSWORD, 7).await;
    step.assert_redirect_to("/login/mfa");
    second_step(&app, &step, "/login/mfa", ("code", "000000"))
        .await
        .assert_invalid(&["code"]);
    let code = mfa::code_at(&secret, mfa::now())?;
    let signed_in = second_step(&app, &step, "/login/mfa", ("code", code.as_str())).await;
    signed_in.assert_authenticated_as(&rosa);

    app.post("/logout")
        .with_cookies_from(&signed_in)
        .with_ip([203, 0, 113, 8])
        .header("user-agent", CHROME_ON_WINDOWS)
        .await
        .assert_redirect()
        .assert_guest();

    let r = Some(rosa.id);
    sorted(vec![
        row("sign_in.password_refused", r, Some("wrong_password"), 7),
        row("sign_in.password_refused", None, Some("wrong_password"), 7),
        row("sign_in.password_accepted", r, None, 7),
        row("sign_in.second_step_refused.app", r, Some("wrong_code"), 7),
        row("sign_in.second_step_passed.app", r, None, 7),
        row("sign_in.completed", r, None, 7),
        row("session.ended", r, Some("signed_out"), 8),
    ])
    .await?;

    // The address typed is nowhere in the log.
    let typed: Option<i64> = db::query!(
        "SELECT count(*) FROM security_log
         WHERE concat_ws(' ', event, reason, device) ILIKE '%nobody%'"
    )
    .scalar()
    .await?;
    assert_eq!(typed, Some(0));

    Ok(())
}

#[laravel::test]
async fn recovery_codes_as_the_second_step_are_logged(app: Application) -> laravel::Result<()> {
    let rosa = rosa().await?;
    let (_, codes) = with_app(&rosa).await?;

    let step = password(&app, "rosa@luzon.test", fixtures::PASSWORD, 7).await;
    second_step(&app, &step, "/login/recovery", ("code", "k7m2p-x9q4t"))
        .await
        .assert_invalid(&["code"]);
    second_step(&app, &step, "/login/recovery", ("code", codes[0].as_str()))
        .await
        .assert_authenticated_as(&rosa);

    let r = Some(rosa.id);
    sorted(vec![
        row("sign_in.password_accepted", r, None, 7),
        row(
            "sign_in.second_step_refused.recovery_code",
            r,
            Some("wrong_code"),
            7,
        ),
        row("sign_in.second_step_passed.recovery_code", r, None, 7),
        row("sign_in.completed", r, None, 7),
    ])
    .await
}

/// The options the server gives the browser in this sign-in.
async fn passkey_options(app: &Application, step: &TestResponse) -> Value {
    app.post("/login/passkey/options")
        .with_cookies_from(step)
        .header("Accept", "application/json")
        .await
        .assert_ok()
        .json()
}

#[laravel::test]
async fn passkeys_as_the_second_step_are_logged(app: Application) -> laravel::Result<()> {
    let rosa = rosa().await?;
    let mut phone = Device::new();
    let (options, state) = passkeys::start_registration(&rosa, &[])?;
    let answer = phone.register(&serde_json::to_value(&options)?).await;
    let answer: RegisterPublicKeyCredential = serde_json::from_value(answer)?;
    let passkey = passkeys::finish_registration(&answer, &state)
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    passkeys::store(rosa.id, "Phone", &passkey).await?;
    recovery::replace(&app::testing::reentered(), rosa.id).await?;

    let step = password(&app, "rosa@luzon.test", fixtures::PASSWORD, 7).await;
    let options = passkey_options(&app, &step).await;
    let right = phone.authenticate(&options).await;
    second_step(
        &app,
        &step,
        "/login/passkey",
        ("credential", "\"not an answer\""),
    )
    .await
    .assert_invalid(&["credential"]);

    // The refusal used up that ceremony; a new one passes.
    let options = passkey_options(&app, &step).await;
    let right_again = phone.authenticate(&options).await;
    assert_ne!(right, right_again);
    second_step(
        &app,
        &step,
        "/login/passkey",
        ("credential", right_again.to_string().as_str()),
    )
    .await
    .assert_authenticated_as(&rosa);

    let r = Some(rosa.id);
    sorted(vec![
        row("sign_in.password_accepted", r, None, 7),
        row(
            "sign_in.second_step_refused.passkey",
            r,
            Some("wrong_code"),
            7,
        ),
        row("sign_in.second_step_passed.passkey", r, None, 7),
        row("sign_in.completed", r, None, 7),
    ])
    .await
}

#[laravel::test]
async fn a_lock_and_the_refusals_while_locked_are_logged(app: Application) -> laravel::Result<()> {
    let rosa = rosa().await?;

    // Ten wrong passwords, each from its own address, lock hers; the same
    // for an address with no account.
    for email in ["rosa@luzon.test", "nobody@luzon.test"] {
        for host in 1..=10 {
            password(&app, email, WRONG, host).await;
        }
    }
    password(&app, "rosa@luzon.test", fixtures::PASSWORD, 11)
        .await
        .assert_invalid(&["email"]);

    let r = Some(rosa.id);
    let mut expected = Vec::new();
    for host in 1..=10 {
        expected.push(row(
            "sign_in.password_refused",
            r,
            Some("wrong_password"),
            host,
        ));
        expected.push(row(
            "sign_in.password_refused",
            None,
            Some("wrong_password"),
            host,
        ));
    }
    expected.extend([
        row("sign_in.locked", r, Some("locked"), 10),
        row("sign_in.locked", None, Some("locked"), 10),
        row("sign_in.password_refused", r, Some("locked"), 11),
    ]);
    sorted(expected).await
}

#[laravel::test]
async fn a_suspended_companys_person_is_refused_and_logged(
    app: Application,
) -> laravel::Result<()> {
    let luzon = fixtures::company("Luzon Freight", "luzon").await?;
    let visayas = fixtures::company("Visayas Freight", "visayas").await?;
    let rosa = fixtures::user("Rosa", "rosa@luzon.test").await?;
    let ana = fixtures::user("Ana", "ana@visayas.test").await?;
    fixtures::member(luzon, rosa.id, "Admin").await?;
    fixtures::member(visayas, ana.id, "Admin").await?;
    db::query!(
        "UPDATE companies SET status = 'suspended', suspended_at = now() WHERE id = {luzon}"
    )
    .update()
    .await?;

    password(&app, "rosa@luzon.test", fixtures::PASSWORD, 7)
        .await
        .assert_invalid(&["email"]);
    password(&app, "ana@visayas.test", fixtures::PASSWORD, 7)
        .await
        .assert_redirect();

    sorted(vec![
        row(
            "sign_in.password_refused",
            Some(rosa.id),
            Some("company_suspended"),
            7,
        ),
        row("sign_in.password_accepted", Some(ana.id), None, 7),
    ])
    .await
}

/// So is someone their company deactivated (W7.1, D-165).
#[laravel::test]
async fn a_deactivated_person_is_refused_and_logged(app: Application) -> laravel::Result<()> {
    let luzon = fixtures::company("Luzon Freight", "luzon").await?;
    let rosa = fixtures::user("Rosa", "rosa@luzon.test").await?;
    let ana = fixtures::user("Ana", "ana@luzon.test").await?;
    fixtures::member(luzon, rosa.id, "Admin").await?;
    fixtures::member(luzon, ana.id, "Staff").await?;
    app::members::deactivate(&app::testing::reentered(), luzon, rosa.id, ana.id).await?;

    password(&app, "ana@luzon.test", fixtures::PASSWORD, 7)
        .await
        .assert_invalid(&["email"]);

    sorted(vec![row(
        "sign_in.password_refused",
        Some(ana.id),
        Some("deactivated"),
        7,
    )])
    .await
}

/// A sign-in whose row cannot be written does not sign in (D-148).
#[laravel::test]
async fn no_session_starts_without_its_row(app: Application) -> laravel::Result<()> {
    let rosa = rosa().await?;
    let (secret, _) = with_app(&rosa).await?;
    db::query!(
        "ALTER TABLE security_log
         ADD CONSTRAINT no_sign_ins CHECK (event <> 'sign_in.completed') NOT VALID"
    )
    .statement()
    .await?;

    let step = password(&app, "rosa@luzon.test", fixtures::PASSWORD, 7).await;
    let code = mfa::code_at(&secret, mfa::now())?;
    let refused = second_step(&app, &step, "/login/mfa", ("code", code.as_str())).await;
    assert!(refused.status().is_server_error(), "{}", refused.status());
    refused.assert_guest();

    // Her session holds no sign-in either.
    app.get("/inbox")
        .with_cookies_from(&step)
        .await
        .assert_redirect_to("/login");

    Ok(())
}
