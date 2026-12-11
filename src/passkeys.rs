//! Passkeys (W1.6, D-144): the second step with the phone's or computer's
//! own lock (fingerprint, face or PIN) instead of a 6-digit code.
//!
//! Laravel for Rust has no WebAuthn support, so this wraps `webauthn-rs`.
//! A ceremony takes two requests: the first sends the browser its options
//! and keeps the ceremony's state, encrypted, in the session; the second
//! checks the browser's answer against that state. A passkey belongs to the
//! domain in `PASSKEY_DOMAIN` (by default the host of `APP_URL`); the browser
//! refuses passkeys on a bare IP address, so local work uses `localhost`.

use laravel::config::Section;
use laravel::crypt;
use laravel::db;
use laravel::str::{self, Ulid};
use laravel::time::Timestamp;
use serde::Serialize;
use serde::de::DeserializeOwned;
use webauthn_rs::prelude::{
    AuthenticationResult, CreationChallengeResponse, CredentialID, Passkey, PasskeyAuthentication,
    PasskeyRegistration, PublicKeyCredential, RegisterPublicKeyCredential,
    RequestChallengeResponse, Url, Webauthn, WebauthnBuilder, WebauthnError,
};

use crate::models::User;
use crate::reentry::Reentered;

/// The domain passkeys are made for.
#[derive(Clone, Section)]
pub struct PasskeySettings {
    /// The main domain, such as `recordant.ph`, so a passkey keeps working
    /// on every part of the site. Without it, the host of `APP_URL`.
    #[env("PASSKEY_DOMAIN")]
    pub domain: Option<String>,
}

/// A name may be this long.
pub const NAME_LENGTH: usize = 60;

fn webauthn() -> laravel::Result<Webauthn> {
    let config = laravel::config();
    let origin = Url::parse(&config.app.url)
        .map_err(|error| laravel::Error::msg(format!("APP_URL is not a URL: {error}")))?;
    let domain = match &config.section::<PasskeySettings>().domain {
        Some(domain) => domain.clone(),
        None => origin
            .host_str()
            .map(str::to_owned)
            .ok_or_else(|| laravel::Error::msg("APP_URL has no host for passkeys"))?,
    };

    WebauthnBuilder::new(&domain, &origin)
        .and_then(|builder| builder.rp_name("Recordant").build())
        .map_err(|error| laravel::Error::msg(format!("passkeys cannot be set up: {error}")))
}

/// A ceremony's state, encrypted for the session.
pub fn seal<T: Serialize>(state: &T) -> laravel::Result<String> {
    crypt::encrypt(state)
}

/// A ceremony's state back from the session.
pub fn open<T: DeserializeOwned>(sealed: &str) -> laravel::Result<T> {
    crypt::decrypt(sealed)
}

/// Options for the browser to make a passkey for `user`, who already has
/// `existing` (the browser will not make a second one on the same device).
pub fn start_registration(
    user: &User,
    existing: &[Passkey],
) -> laravel::Result<(CreationChallengeResponse, PasskeyRegistration)> {
    let exclude: Vec<CredentialID> = existing.iter().map(|key| key.cred_id().clone()).collect();
    webauthn()?
        .start_passkey_registration(
            user.passkey_handle,
            &user.email,
            &user.name,
            (!exclude.is_empty()).then_some(exclude),
        )
        .map_err(|error| laravel::Error::msg(format!("a passkey could not be started: {error}")))
}

/// The browser's new passkey, if it answers `state`; otherwise why not.
///
/// # Errors
///
/// Returns why the answer was refused: the wrong address or challenge, or
/// a device that did not check who the person is.
pub fn finish_registration(
    answer: &RegisterPublicKeyCredential,
    state: &PasskeyRegistration,
) -> Result<Passkey, WebauthnError> {
    webauthn()
        .map_err(|_| WebauthnError::Configuration)?
        .finish_passkey_registration(answer, state)
        .inspect_err(|error| tracing::info!(%error, "a passkey was refused at registration"))
}

/// Options for the browser to sign in with one of `passkeys`.
pub fn start_authentication(
    passkeys: &[Passkey],
) -> laravel::Result<(RequestChallengeResponse, PasskeyAuthentication)> {
    webauthn()?
        .start_passkey_authentication(passkeys)
        .map_err(|error| laravel::Error::msg(format!("a passkey sign-in could not start: {error}")))
}

/// The result, if the browser's answer matches `state`: the right passkey,
/// the right address and challenge, the person verified, and a signature
/// counter that has not gone back (a sign of a copied passkey).
///
/// # Errors
///
/// Returns why the answer was refused.
pub fn finish_authentication(
    answer: &PublicKeyCredential,
    state: &PasskeyAuthentication,
) -> Result<AuthenticationResult, WebauthnError> {
    webauthn()
        .map_err(|_| WebauthnError::Configuration)?
        .finish_passkey_authentication(answer, state)
        .inspect_err(|error| tracing::info!(%error, "a passkey was refused at sign-in"))
}

/// One of a person's passkeys, as stored.
pub struct Stored {
    pub id: Ulid,
    pub name: String,
    pub created_at: Timestamp,
    pub last_used_at: Option<Timestamp>,
    pub passkey: Passkey,
}

/// The key a credential is found by: its id in hex.
fn credential_key(id: &CredentialID) -> String {
    let bytes: &[u8] = id.as_ref();
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The passkeys of `user_id`, oldest first.
pub async fn of(user_id: i64) -> laravel::Result<Vec<Stored>> {
    let rows = db::query!(
        "SELECT id, name, created_at, last_used_at, credential FROM passkeys
         WHERE user_id = {user_id} ORDER BY created_at, id"
    )
    .select()
    .await?;

    rows.iter()
        .map(|row| {
            Ok(Stored {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
                created_at: row.try_get("created_at")?,
                last_used_at: row.try_get("last_used_at")?,
                passkey: serde_json::from_value(row.try_get::<serde_json::Value>("credential")?)?,
            })
        })
        .collect()
}

/// How many passkeys `user_id` has.
pub async fn count(user_id: i64) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT count(*) FROM passkeys WHERE user_id = {user_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or_default(),
    )
}

/// Keep `passkey` for `user_id` under `name`. False if that passkey is
/// already kept, for this person or anyone else.
pub async fn store(user_id: i64, name: &str, passkey: &Passkey) -> laravel::Result<bool> {
    let id = str::ulid();
    let credential_id = credential_key(passkey.cred_id());
    let credential = serde_json::to_value(passkey)?;
    let name: String = name.trim().chars().take(NAME_LENGTH).collect();

    let stored = db::query!(
        "INSERT INTO passkeys (id, user_id, credential_id, name, credential)
         VALUES ({id}, {user_id}, {credential_id}, {name}, {credential})
         ON CONFLICT (credential_id) DO NOTHING"
    )
    .insert()
    .await?;

    Ok(stored.rows_affected() == 1)
}

/// Record a sign-in with one of `user_id`'s passkeys: when, and its new
/// counter. False if the passkey is not theirs.
pub async fn record_use(user_id: i64, result: &AuthenticationResult) -> laravel::Result<bool> {
    let key = credential_key(result.cred_id());
    let Some(row) = db::query!(
        "SELECT credential FROM passkeys WHERE user_id = {user_id} AND credential_id = {key}"
    )
    .select_one()
    .await?
    else {
        return Ok(false);
    };

    let mut passkey: Passkey = serde_json::from_value(row.try_get("credential")?)?;
    passkey.update_credential(result);
    let credential = serde_json::to_value(&passkey)?;

    db::query!(
        "UPDATE passkeys SET credential = {credential}, last_used_at = now()
         WHERE user_id = {user_id} AND credential_id = {key}"
    )
    .update()
    .await?;
    Ok(true)
}

/// What became of a request to remove a passkey.
#[derive(Debug, PartialEq, Eq)]
pub enum Removal {
    Removed,
    /// It is the person's last way to pass the second step: another
    /// passkey or an authenticator app comes first (D-144). Recovery codes
    /// do not count; they only stand in for one.
    LastWayIn,
    /// The person has no passkey with that id.
    NotFound,
}

/// Remove passkey `id` of `user`, unless it is their last way in. A
/// dangerous action: it takes a password re-entry.
///
/// Two removals sent at the same moment could each see the other's passkey
/// still there. Only the person can send them, in their own session and
/// after typing their password, and they could change every way in anyway;
/// the next sign-in then asks them to set one up again, as after a reset.
///
/// # Errors
///
/// Returns the query's error.
pub async fn remove(_reentered: &Reentered, user: &User, id: Ulid) -> laravel::Result<Removal> {
    let user_id = user.id;
    let has_app = user.mfa_confirmed_at.is_some();
    let removed = db::query!(
        "DELETE FROM passkeys WHERE user_id = {user_id} AND id = {id}
           AND ({has_app} OR EXISTS (
                 SELECT 1 FROM passkeys other WHERE other.user_id = {user_id} AND other.id <> {id}))"
    )
    .delete()
    .await?;
    if removed == 1 {
        return Ok(Removal::Removed);
    }

    let exists = db::query!("SELECT 1 FROM passkeys WHERE user_id = {user_id} AND id = {id}")
        .select_one()
        .await?
        .is_some();
    Ok(if exists {
        Removal::LastWayIn
    } else {
        Removal::NotFound
    })
}
