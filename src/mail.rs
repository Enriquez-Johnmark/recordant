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

/// Sent to the people who manage a Confidential folder when a company admin
/// adds themselves to it (W2.8, D-152), or to the company's other admins
/// when nobody else manages it, so a look inside is never silent.
#[derive(Mailable)]
#[mail(subject = "An admin added themselves to a Confidential folder")]
pub struct ConfidentialFolderJoined {
    pub name: String,
    pub admin: String,
    pub company: String,
    pub folder: String,
    /// View, Contribute or Manage.
    pub level: String,
    /// When, as people in the Philippines read it.
    pub at: String,
    pub folder_url: String,
}

/// Sent to the people who manage a Confidential folder when an admin's
/// change to a person lets them into it (W7.1, D-165). See
/// `src/confidential.rs`.
#[derive(Debug, Mailable)]
#[mail(subject = "Someone can now open a Confidential folder")]
pub struct ConfidentialFolderOpened {
    pub name: String,
    pub person: String,
    pub company: String,
    /// What the admin did, as a sentence without its full stop.
    pub what: String,
    /// Each Folder with the level they have there.
    pub folders: Vec<String>,
    /// When, as people in the Philippines read it.
    pub at: String,
    pub folders_url: String,
}

/// Sent to someone whose two-step sign-in a company admin reset (W7.1,
/// D-165), so one nobody asked for does not go unnoticed.
#[derive(Mailable)]
#[mail(subject = "Your two-step sign-in was reset")]
pub struct TwoStepResetByAdmin {
    pub name: String,
    pub admin: String,
    pub company: String,
    /// When, as people in the Philippines read it.
    pub at: String,
    pub login_url: String,
}

/// A moment in seconds as a date and time in Manila (D-063), for an email.
#[must_use]
pub fn manila(seconds: i64) -> String {
    laravel::time::Timestamp::from_second(seconds)
        .ok()
        .and_then(|moment| moment.in_tz("Asia/Manila").ok())
        .map_or_else(String::new, |moment| {
            moment.strftime("%B %-d, %Y, %-I:%M %p").to_string()
        })
}
