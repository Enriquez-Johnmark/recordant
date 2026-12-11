//! W1.6 (F1.5, D-144): passkeys. A software device answers the options the
//! server sends, as a browser would, so these tests go through the real
//! checks: the passkey works only on our address, only once per challenge,
//! only when the device checked who the person is, and not when its
//! signature counter goes back. A passkey is kept once, for one person, and
//! only its owner can use or remove it.

mod support;

use app::models::User;
use app::passkeys::{self, Removal};
use app::testing::{fixtures, reentered};
use app::{mfa, recovery};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::Value;
use support::passkey::Device;
use webauthn_rs::prelude::{
    AuthenticationResult, Passkey, PublicKeyCredential, RegisterPublicKeyCredential, WebauthnError,
};

/// Make a passkey for `user` on `device` and return it as the server keeps it.
async fn make(device: &mut Device, user: &User) -> laravel::Result<Passkey> {
    let (options, state) = passkeys::start_registration(user, &[])?;
    let answer = device.register(&serde_json::to_value(&options)?).await;
    let answer: RegisterPublicKeyCredential = serde_json::from_value(answer)?;
    passkeys::finish_registration(&answer, &state).map_err(|error| {
        laravel::Error::msg(format!("the server refused the new passkey: {error}"))
    })
}

/// Ask `device` to sign in with `keys`; the server's verdict.
async fn sign_in(
    device: &mut Device,
    keys: &[Passkey],
) -> laravel::Result<Result<AuthenticationResult, WebauthnError>> {
    let (options, state) = passkeys::start_authentication(keys)?;
    let answer = device.authenticate(&serde_json::to_value(&options)?).await;
    let answer: PublicKeyCredential = serde_json::from_value(answer)?;
    Ok(passkeys::finish_authentication(&answer, &state))
}

/// The signature counter kept in `user_id`'s only passkey.
async fn kept_counter(user_id: i64) -> laravel::Result<u32> {
    let credential: Value = db::query!("SELECT credential FROM passkeys WHERE user_id = {user_id}")
        .scalar()
        .await?
        .expect("a passkey");
    let counter = credential["cred"]["counter"]
        .as_u64()
        .ok_or_else(|| laravel::Error::msg(format!("no counter in {credential}")))?;
    Ok(u32::try_from(counter)?)
}

fn keys(stored: &[passkeys::Stored]) -> Vec<Passkey> {
    stored.iter().map(|key| key.passkey.clone()).collect()
}

#[laravel::test]
async fn a_passkey_made_on_a_device_signs_its_owner_in(_app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.com").await?;
    let mut phone = Device::new();

    let passkey = make(&mut phone, &ana).await?;
    assert!(passkeys::store(ana.id, "  Ana's phone  ", &passkey).await?);

    let stored = passkeys::of(ana.id).await?;
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].name, "Ana's phone");
    assert!(stored[0].last_used_at.is_none());
    assert_eq!(passkeys::count(ana.id).await?, 1);

    let result = sign_in(&mut phone, &keys(&stored))
        .await?
        .expect("the server accepts its own passkey");
    assert!(result.user_verified());
    assert!(passkeys::record_use(ana.id, &result).await?);

    let stored = passkeys::of(ana.id).await?;
    assert!(stored[0].last_used_at.is_some(), "the use is recorded");
    assert!(result.counter() > 0);
    assert_eq!(
        kept_counter(ana.id).await?,
        result.counter(),
        "the new counter is kept"
    );

    Ok(())
}

#[laravel::test]
async fn a_passkey_does_not_sign_in_on_a_site_pretending_to_be_ours(
    _app: Application,
) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.com").await?;
    let mut phone = Device::new();
    let passkey = make(&mut phone, &ana).await?;

    // Same domain, so the device signs, but another address: the answer
    // names the address it was made on, and the server checks it.
    let ours = laravel::config().app.url.clone();
    let mut other = webauthn_rs::prelude::Url::parse(&ours)?;
    other
        .set_port(Some(other.port_or_known_default().unwrap_or(80) + 1))
        .map_err(|()| laravel::Error::msg("a port"))?;
    phone.go_to(other.as_str());

    let refused = sign_in(&mut phone, &[passkey]).await?;
    assert!(
        matches!(refused, Err(WebauthnError::InvalidRPOrigin)),
        "{refused:?}"
    );

    Ok(())
}

#[laravel::test]
async fn an_answer_works_only_for_the_challenge_it_answers(
    _app: Application,
) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.com").await?;
    let mut phone = Device::new();
    let passkey = make(&mut phone, &ana).await?;
    let keys = [passkey];

    let (first, first_state) = passkeys::start_authentication(&keys)?;
    let (_, second_state) = passkeys::start_authentication(&keys)?;
    let answer = phone.authenticate(&serde_json::to_value(&first)?).await;
    let answer: PublicKeyCredential = serde_json::from_value(answer)?;

    let refused = passkeys::finish_authentication(&answer, &second_state);
    assert!(
        matches!(refused, Err(WebauthnError::MismatchedChallenge)),
        "{refused:?}"
    );
    assert!(passkeys::finish_authentication(&answer, &first_state).is_ok());

    Ok(())
}

#[laravel::test]
async fn the_device_must_check_who_the_person_is(_app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.com").await?;

    // A key that is only touched cannot become a passkey …
    let mut key = Device::touch_only();
    let (options, state) = passkeys::start_registration(&ana, &[])?;
    let mut options = serde_json::to_value(&options)?;
    // … even when a tampered page tells it the check is not needed.
    options["publicKey"]["authenticatorSelection"]["userVerification"] = Value::from("discouraged");
    let answer: RegisterPublicKeyCredential = serde_json::from_value(key.register(&options).await)?;
    let refused = passkeys::finish_registration(&answer, &state);
    assert!(
        matches!(refused, Err(WebauthnError::UserNotVerified)),
        "{refused:?}"
    );

    // And a sign-in without the check is refused.
    let mut phone = Device::new();
    let passkey = make(&mut phone, &ana).await?;
    let (options, state) = passkeys::start_authentication(&[passkey])?;
    let mut options = serde_json::to_value(&options)?;
    options["publicKey"]["userVerification"] = Value::from("discouraged");
    // The same passkey, on a device that skips the check.
    let mut skipping = Device::touch_only();
    skipping.copy_passkeys_from(&phone);
    let answer: PublicKeyCredential =
        serde_json::from_value(skipping.authenticate(&options).await)?;
    let refused = passkeys::finish_authentication(&answer, &state);
    assert!(
        matches!(refused, Err(WebauthnError::UserNotVerified)),
        "{refused:?}"
    );

    Ok(())
}

#[laravel::test]
async fn a_counter_that_goes_back_is_refused(_app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.com").await?;
    let mut phone = Device::new();
    let passkey = make(&mut phone, &ana).await?;
    passkeys::store(ana.id, "Phone", &passkey).await?;

    let result = sign_in(&mut phone, &keys(&passkeys::of(ana.id).await?))
        .await?
        .expect("signed in");
    passkeys::record_use(ana.id, &result).await?;

    // A copy of the passkey made before that sign-in.
    phone.wind_counter_back(0);
    let refused = sign_in(&mut phone, &keys(&passkeys::of(ana.id).await?)).await?;
    assert!(
        matches!(refused, Err(WebauthnError::CredentialPossibleCompromise)),
        "{refused:?}"
    );

    Ok(())
}

#[laravel::test]
async fn a_passkey_is_kept_once_for_one_person(_app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.com").await?;
    let ben = fixtures::user("Ben", "ben@example.com").await?;
    let mut phone = Device::new();
    let passkey = make(&mut phone, &ana).await?;

    assert!(passkeys::store(ana.id, "Phone", &passkey).await?);
    assert!(!passkeys::store(ana.id, "Phone again", &passkey).await?);
    assert!(!passkeys::store(ben.id, "Not mine", &passkey).await?);

    assert_eq!(passkeys::count(ana.id).await?, 1);
    assert_eq!(passkeys::count(ben.id).await?, 0);

    Ok(())
}

#[laravel::test]
async fn only_the_owner_can_use_or_remove_a_passkey(_app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.com").await?;
    let ben = fixtures::user("Ben", "ben@example.com").await?;
    let mut phone = Device::new();
    let passkey = make(&mut phone, &ana).await?;
    passkeys::store(ana.id, "Phone", &passkey).await?;
    let stored = passkeys::of(ana.id).await?;

    let result = sign_in(&mut phone, &keys(&stored))
        .await?
        .expect("signed in");
    assert!(!passkeys::record_use(ben.id, &result).await?);
    assert!(passkeys::of(ana.id).await?[0].last_used_at.is_none());

    // Ben has a way in of his own, so only ownership stops him.
    let mut bens_phone = Device::new();
    let bens = make(&mut bens_phone, &ben).await?;
    passkeys::store(ben.id, "Ben's phone", &bens).await?;
    assert_eq!(
        passkeys::remove(&reentered(), &ben, stored[0].id).await?,
        Removal::NotFound
    );
    assert_eq!(passkeys::count(ana.id).await?, 1);

    Ok(())
}

#[laravel::test]
async fn the_last_way_in_cannot_be_removed(_app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.com").await?;
    let mut phone = Device::new();
    let first = make(&mut phone, &ana).await?;
    passkeys::store(ana.id, "Phone", &first).await?;
    // Recovery codes only stand in for a way in; they do not count.
    recovery::replace(&reentered(), ana.id).await?;
    let only = passkeys::of(ana.id).await?[0].id;

    assert_eq!(
        passkeys::remove(&reentered(), &ana, only).await?,
        Removal::LastWayIn
    );
    assert_eq!(passkeys::count(ana.id).await?, 1);
    assert!(!User::remove_authenticator(&reentered(), ana.id).await?);

    // With a second passkey, either can go, but not both.
    let mut laptop = Device::new();
    let second = make(&mut laptop, &ana).await?;
    passkeys::store(ana.id, "Laptop", &second).await?;
    assert_eq!(
        passkeys::remove(&reentered(), &ana, only).await?,
        Removal::Removed
    );
    let last = passkeys::of(ana.id).await?[0].id;
    assert_eq!(
        passkeys::remove(&reentered(), &ana, last).await?,
        Removal::LastWayIn
    );

    // With an authenticator app, the last passkey can go; then the app is
    // the last way in.
    let encrypted = mfa::encrypt(&mfa::new_secret())?;
    User::replace_authenticator(&reentered(), ana.id, &encrypted, 0).await?;
    let ana = User::find(ana.id).await?.expect("Ana");
    assert_eq!(
        passkeys::remove(&reentered(), &ana, last).await?,
        Removal::Removed
    );
    assert!(!User::remove_authenticator(&reentered(), ana.id).await?);
    assert!(User::find(ana.id).await?.expect("Ana").mfa_secret.is_some());

    // With a passkey back, the app can go.
    passkeys::store(ana.id, "Phone again", &first).await?;
    assert!(User::remove_authenticator(&reentered(), ana.id).await?);
    let ana = User::find(ana.id).await?.expect("Ana");
    assert!(ana.mfa_secret.is_none() && ana.mfa_confirmed_at.is_none());
    assert_eq!(passkeys::count(ana.id).await?, 1);

    Ok(())
}

#[laravel::test]
async fn names_are_trimmed_and_cut_to_sixty_characters(_app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.com").await?;
    let mut phone = Device::new();
    let passkey = make(&mut phone, &ana).await?;

    let long = format!("  {}", "ñ".repeat(70));
    passkeys::store(ana.id, &long, &passkey).await?;

    assert_eq!(passkeys::of(ana.id).await?[0].name, "ñ".repeat(60));

    Ok(())
}

#[laravel::test]
async fn devices_know_a_person_by_a_random_handle(_app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.com").await?;
    let ben = fixtures::user("Ben", "ben@example.com").await?;
    assert_ne!(ana.passkey_handle, ben.passkey_handle);
    assert!(!ana.passkey_handle.is_nil());

    let stored: laravel::str::Uuid =
        db::query!("SELECT passkey_handle FROM users WHERE id = {ana.id}")
            .scalar()
            .await?
            .expect("a handle");
    assert_eq!(ana.passkey_handle, stored);

    // The device is given the handle, never the database id or the email.
    let (options, _) = passkeys::start_registration(&ana, &[])?;
    let given: &[u8] = options.public_key.user.id.as_ref();
    assert_eq!(given, ana.passkey_handle.as_bytes());

    Ok(())
}

#[laravel::test]
async fn a_device_is_not_asked_for_a_second_passkey(_app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.com").await?;
    let mut phone = Device::new();
    let passkey = make(&mut phone, &ana).await?;

    let (options, _) = passkeys::start_registration(&ana, std::slice::from_ref(&passkey))?;
    let excluded = options
        .public_key
        .exclude_credentials
        .expect("the passkey is excluded");
    assert_eq!(excluded.len(), 1);
    assert_eq!(&excluded[0].id, passkey.cred_id());

    Ok(())
}

/// The site on a subdomain, with passkeys made for the main domain, as
/// production sets `PASSKEY_DOMAIN` (D-144).
fn app_on_a_subdomain() -> Application {
    app::testing::configure()
        .with_envs([
            ("APP_URL", "https://app.recordant.test"),
            ("PASSKEY_DOMAIN", "recordant.test"),
        ])
        .create()
}

/// A passkey domain that is not the site's own.
fn app_with_a_foreign_passkey_domain() -> Application {
    app::testing::configure()
        .with_envs([("PASSKEY_DOMAIN", "example.test")])
        .create()
}

#[laravel::test(app = app_on_a_subdomain)]
async fn passkeys_belong_to_the_main_domain_when_it_is_set(
    _app: Application,
) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let (options, _) = passkeys::start_registration(&ana, &[])?;
    assert_eq!(
        serde_json::to_value(&options)?["publicKey"]["rp"]["id"],
        "recordant.test"
    );

    // A device on the subdomain makes one, and signs in with it there.
    let mut phone = Device::new();
    let passkey = make(&mut phone, &ana).await?;
    sign_in(&mut phone, std::slice::from_ref(&passkey))
        .await?
        .map_err(|error| laravel::Error::msg(error.to_string()))?;

    Ok(())
}

#[laravel::test(app = app_with_a_foreign_passkey_domain)]
async fn a_passkey_domain_that_is_not_the_sites_is_refused(
    _app: Application,
) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let refused =
        passkeys::start_registration(&ana, &[]).expect_err("no passkeys for example.test");
    assert!(
        format!("{refused:#}").contains("passkeys cannot be set up"),
        "{refused:#}"
    );

    Ok(())
}
