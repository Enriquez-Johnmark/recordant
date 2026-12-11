//! Emails Recordant writes itself. The framework writes the password-reset
//! and verification links.

use laravel::mail::Mailable;

/// Sent when someone signs in with one of the person's recovery codes
/// (W1.6, D-144), so a stolen code does not go unnoticed.
#[derive(Mailable)]
#[mail(subject = "A recovery code was used to sign in to your account")]
pub struct RecoveryCodeUsed {
    pub name: String,
    /// Unused codes left after this one.
    pub remaining: i64,
    pub account_url: String,
}

impl RecoveryCodeUsed {
    pub fn new(name: &str, remaining: i64) -> Self {
        Self {
            name: name.to_owned(),
            remaining,
            account_url: format!("{}/account", laravel::config().app.url),
        }
    }
}
