//! Time-based one-time codes from an authenticator app (RFC 6238).
//!
//! Laravel for Rust has no MFA of its own, so this wraps the `totp-rs` crate:
//! 6 digits, 30-second steps, one step of clock skew either side. Secrets are
//! encrypted with the app key before they reach the database, and each
//! accepted step is recorded so the same code can't be used twice.

use laravel::crypt;
use totp_rs::{Builder, Secret, Totp};

const ISSUER: &str = "Recordant";

/// A new random secret, base32-encoded for the authenticator app.
pub fn new_secret() -> String {
    Secret::generate().to_base32()
}

fn totp(secret: &str, account: &str) -> laravel::Result<Totp> {
    let secret = Secret::try_from_base32(secret)
        .map_err(|_| laravel::Error::msg("the MFA secret is not valid base32"))?;

    Builder::new()
        .with_secret(secret)
        .with_issuer(Some(ISSUER))
        .with_account_name(account)
        .build()
        .map_err(|error| laravel::Error::msg(format!("the MFA secret is unusable: {error}")))
}

/// The QR code for enrolment, as a `data:` URL the page can show directly.
pub fn qr_data_url(secret: &str, account: &str) -> laravel::Result<String> {
    let png = totp(secret, account)?
        .to_qr_base64()
        .map_err(|error| laravel::Error::msg(format!("the QR code could not be drawn: {error}")))?;

    Ok(format!("data:image/png;base64,{png}"))
}

/// The time step `code` matches at `now`, if it matches one and that step is
/// newer than `last_step` (so a code is accepted only once).
pub fn verify(
    secret: &str,
    code: &str,
    last_step: Option<i64>,
    now: u64,
) -> laravel::Result<Option<i64>> {
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let step = totp(secret, "check")?
        .check(&code, now)
        .map(|step| step as i64);

    Ok(step.filter(|step| last_step.is_none_or(|last| *step > last)))
}

/// The code for `now`; used by tests in place of a phone.
pub fn code_at(secret: &str, now: u64) -> laravel::Result<String> {
    Ok(totp(secret, "check")?.generate(now).to_string())
}

pub fn encrypt(secret: &str) -> laravel::Result<String> {
    crypt::encrypt_string(secret)
}

pub fn decrypt(stored: &str) -> laravel::Result<String> {
    crypt::decrypt_string(stored)
}

/// Seconds since the Unix epoch on the application clock (moves in tests).
pub fn now() -> u64 {
    u64::try_from(laravel::now().timestamp().as_second()).unwrap_or_default()
}
