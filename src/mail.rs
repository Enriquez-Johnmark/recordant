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

/// Sent when a Google or Microsoft account signs the person in for the first
/// time (W15.8, D-221), so one that is not theirs does not go unnoticed.
#[derive(Mailable)]
#[mail(subject = "Your {provider} account now signs you in to Recordant")]
pub struct AccountConnected {
    pub name: String,
    /// Google or Microsoft.
    pub provider: String,
    /// The account's address there.
    pub address: String,
    pub account_url: String,
}

impl AccountConnected {
    pub fn new(name: &str, provider: &str, address: &str) -> Self {
        Self {
            name: name.to_owned(),
            provider: provider.to_owned(),
            address: address.to_owned(),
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

/// Sent when an admin asked for an export of every record of the company
/// (W9.6, D-212), to its other admins and to whoever manages a Confidential
/// folder. See `src/exports.rs`.
#[derive(Debug, Mailable)]
#[mail(subject = "Every record of {company} is being exported")]
pub struct ExportAsked {
    pub name: String,
    pub admin: String,
    pub company: String,
    /// When, as people in the Philippines read it.
    pub at: String,
    pub days: i64,
}

/// Sent to that admin when it is ready, or when it could not be made.
#[derive(Debug, Mailable)]
#[mail(subject = "{subject}")]
pub struct ExportOver {
    pub subject: String,
    pub name: String,
    pub company: String,
    /// Until when it can be fetched; none when there is no export.
    pub until: Option<String>,
    /// How many files are missing or not as they were accepted.
    pub problems: usize,
    pub url: String,
}

/// Sent to a company's admins when someone of our staff asks to be let in
/// (W9.1, D-234). See `src/support.rs`.
#[derive(Debug, Mailable)]
#[mail(subject = "Recordant Support asks to look at records of {company}")]
pub struct SupportAsked {
    pub name: String,
    pub company: String,
    pub ticket: String,
    pub reason: String,
    pub hours: i16,
    pub url: String,
}

/// Sent to them at once when a second one of our staff let the first in
/// without an admin, which D-057 allows in an emergency alone.
#[derive(Debug, Mailable)]
#[mail(subject = "Recordant Support was let into {company} in an emergency")]
pub struct SupportEmergency {
    pub name: String,
    pub company: String,
    pub ticket: String,
    pub reason: String,
    /// When, as people in the Philippines read it.
    pub at: String,
    pub url: String,
}

/// Sent to someone with news of Documents they took part in, when they chose
/// to have it by email (W10.5, D-228). It names nobody and nothing: see
/// `notifications::email`.
#[derive(Debug, Mailable)]
#[mail(subject = "New notifications in Recordant")]
pub struct NewNotifications {
    pub name: String,
    pub company: String,
    /// So many of each kind.
    pub lines: Vec<String>,
    pub url: String,
}

/// Sent to whoever connected other software, when we stop telling it of
/// changes because nothing got through (W15.2, D-241).
#[derive(Debug, Mailable)]
#[mail(subject = "Recordant can't reach your software")]
pub struct WebhookStopped {
    pub name: String,
    pub company: String,
    pub connection: String,
    pub url: String,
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

/// Sent to a company's admins when a stored file of theirs is not what was
/// stored, and when that is over (W5.3, D-196). It names no file: see
/// `fixity::tell`.
#[derive(Debug, Mailable)]
#[mail(subject = "{subject}")]
pub struct FileNoLongerMatches {
    pub subject: String,
    pub name: String,
    pub company: String,
    pub over: bool,
}

/// Sent to the sender of a file with a virus and to the company's admins
/// (W3.3, D-047). It names no file: see `quarantine::tell_of_viruses`.
#[derive(Debug, Mailable)]
#[mail(subject = "A virus was found in a file")]
pub struct VirusFound {
    pub name: String,
    pub sender: String,
    /// Whether it goes to the sender.
    pub own: bool,
    pub company: String,
    /// The virus, as the scanner calls it.
    pub virus: String,
    /// When it was sent, as people in the Philippines read it.
    pub at: String,
}

/// Sent to a company's admins, once a day at most, when emails to its address
/// for scans are held (W10.4, D-256). See `scan_mail::tell`.
#[derive(Debug, Mailable)]
#[mail(subject = "Emails to {company} are held")]
pub struct MailHeld {
    pub name: String,
    pub company: String,
    pub count: i64,
    /// The page where they decide.
    pub url: String,
}

/// Sent when a virus was found in a file as it was unlocked (W14.7), to who
/// gave its password and to the company's admins. It names no file: see
/// `unlocking::tell_of_viruses`.
#[derive(Debug, Mailable)]
#[mail(subject = "A virus was found in a file")]
pub struct VirusUnlocked {
    pub name: String,
    pub asker: String,
    /// Whether it goes to who gave the password.
    pub own: bool,
    pub company: String,
    /// The virus, as the scanner calls it.
    pub virus: String,
    /// When the password was given, as people in the Philippines read it.
    pub at: String,
}

/// Sent to a company's admins when a virus was found in files that are stored
/// (W16.8, D-257). It names no file: see `viruses::tell`.
#[derive(Debug, Mailable)]
#[mail(subject = "A virus was found in a stored file")]
pub struct VirusStored {
    pub name: String,
    pub company: String,
    /// How many files, those they were told of before left out.
    pub files: usize,
}

/// Sent to a company's admins, once a month at most, when something was not
/// sent to AI because of the company's limit (W14.1, D-259). See `ai::tell`.
#[derive(Debug, Mailable)]
#[mail(subject = "{company} reached its limit for AI this month")]
pub struct AiLimitReached {
    pub name: String,
    pub company: String,
    /// In US dollars.
    pub limit: String,
}

/// Sent to a company's admins once a week, unless they turned it off: the
/// fingerprint of their Activity log (W11.6, D-226). See `digests::tell`.
#[derive(Debug, Mailable)]
#[mail(subject = "This week's fingerprint of {company}'s Activity log")]
pub struct LogFingerprint {
    pub name: String,
    pub company: String,
    pub entries: i64,
    pub fingerprint: String,
    /// When it was made, as people in the Philippines read it.
    pub at: String,
    /// Whether an authority put its time-stamp on it.
    pub stamped: bool,
    pub url: String,
}

/// Sent to us when the checks of files are in trouble, and when that is over
/// (W3.3, D-193). See `src/alerts.rs`.
#[derive(Debug, Mailable)]
#[mail(subject = "Recordant: {subject}")]
pub struct Alert {
    pub subject: String,
    pub what: String,
    /// When, as people in the Philippines read it.
    pub at: String,
}

/// Sent to someone outside a company whom its admin invited to the client
/// portal (W12.2, D-250). See `src/portal.rs`.
#[derive(Debug, Mailable)]
#[mail(subject = "{inviter} invited you to the client portal of {company}")]
pub struct PortalInvitation {
    pub name: String,
    pub inviter: String,
    pub company: String,
    /// The expiry, as people in the Philippines read it.
    pub expires: String,
    pub url: String,
}

/// Sent to them when a Folder is opened to them: not which, only that
/// something is there.
#[derive(Debug, Mailable)]
#[mail(subject = "{company} opened documents to you")]
pub struct PortalOpened {
    pub name: String,
    pub company: String,
    pub url: String,
}

/// Sent to them when they are asked for a Document, and again before its day.
/// What is asked for is in the portal alone.
#[derive(Debug, Mailable)]
#[mail(subject = "{subject}")]
pub struct PortalAsked {
    pub subject: String,
    pub name: String,
    pub company: String,
    pub due_on: Option<String>,
    pub url: String,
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
