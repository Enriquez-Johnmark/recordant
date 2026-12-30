//! What we are told by email when the checks of files are in trouble (W3.3,
//! D-193), a stored file is not what was stored (W5.3, D-196) or an Activity
//! log is not as it was (W5.2, D-197), or a server or its queues are in
//! trouble (W7.6, D-208): once when something starts, once a day while it
//! lasts and once when it is over. No company and no file is named.

use std::str::FromStr;

use laravel::config::Section;
use laravel::db;
use laravel::mail;
use laravel::str::Ulid;

use crate::mail::{Alert, manila};
use crate::{leaving, restore_checks, servers, support, tenancy};

/// Who is told, on the web server.
#[derive(Clone, Section)]
pub struct Alerts {
    /// One or more email addresses, with commas between them.
    #[env("ALERTS_TO", default = Recipients::default())]
    pub to: Recipients,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recipients(Vec<String>);

impl Recipients {
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(String::as_str)
    }

    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl FromStr for Recipients {
    type Err = String;

    fn from_str(list: &str) -> Result<Self, Self::Err> {
        list.split(',')
            .map(str::trim)
            .filter(|one| !one.is_empty())
            .map(|one| match one.split_once('@') {
                Some((name, host)) if !name.is_empty() && host.contains('.') => Ok(one.to_owned()),
                _ => Err(format!("`{one}` is not an email address")),
            })
            .collect::<Result<_, _>>()
            .map(Self)
    }
}

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;

/// How long a file may wait for its checks, and the scanner may be silent.
const LONGEST_WAIT: i64 = 15 * MINUTE;
/// A file of an import waits behind everyone else's, and there may be 10,000
/// of them (W15.4, D-220).
const LONGEST_WAIT_OF_AN_IMPORT: i64 = 2 * 24 * 60 * MINUTE;

/// How old the scanner's signatures may be. ClamAV publishes them about once
/// a day, so those of a healthy scanner reach a day and some hours.
const OLDEST_SIGNATURES: i64 = 48 * HOUR;

/// When what lasts is told again. An hour less than a day, for what is looked
/// at once a night and not to the second.
const AGAIN: i64 = 23 * HOUR;

/// Something that is wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Files have waited too long to be checked.
    FilesWait,
    /// The scanner gives no answer, or the worker that asks it is down.
    ScannerSilent,
    SignaturesOld,
    /// A stored file is not what was stored (W5.3).
    FileChanged,
    /// A stored file was not checked for 90 days (W5.3), or not shown to the
    /// virus scanner again (W16.8).
    ChecksLate,
    /// A virus was found in a stored file (W16.8).
    VirusStored,
    /// An Activity log's hash chain does not hold (W5.2).
    LogChanged,
    /// An Activity log was not checked, or its digest not kept (W5.2).
    LogUnchecked,
    /// The time-stamp authority gave a digest none (W11.6).
    LogNotStamped,
    /// Rows of our Security log have no copy outside the database (W5.5).
    SecurityLogWaits,
    /// A permanent delete is not in the ledger outside the database (W7.4).
    DeletionWaits,
    /// A company that left was not deleted in time (W7.3).
    CompanyOverdue,
    /// Emails are not sent, ours included (W7.6).
    MailWaits,
    /// Nobody works on a queue (W7.6).
    QueueWaits,
    /// A job failed for good since yesterday (W7.6).
    JobFailed,
    /// A server's disk is nearly full (W7.6).
    DiskFull,
    /// A server's clock is off (W1.12, W7.6).
    ClockOff,
    /// Someone of ours is in a company without an admin's yes (W9.1).
    EmergencyAccess,
    /// What came back from a backup is not whole (W7.5).
    RestoreFailed,
    /// Nobody knows whether a backup would come back (W7.5).
    RestoreLate,
}

/// What [`look`] sees to, every minute.
const OF_CHECKS: [Kind; 3] = [Kind::FilesWait, Kind::ScannerSilent, Kind::SignaturesOld];

/// What [`look_at_stored_files`] sees to, every hour.
const OF_STORED_FILES: [Kind; 3] = [Kind::FileChanged, Kind::ChecksLate, Kind::VirusStored];

/// What [`look_at_activity_logs`] sees to, every night.
const OF_ACTIVITY_LOGS: [Kind; 3] = [Kind::LogChanged, Kind::LogUnchecked, Kind::LogNotStamped];

/// What [`look_at_the_servers`] sees to, every five minutes.
const OF_SERVERS: [Kind; 5] = [
    Kind::MailWaits,
    Kind::QueueWaits,
    Kind::JobFailed,
    Kind::DiskFull,
    Kind::ClockOff,
];

/// What [`look_at_restores`] sees to.
const OF_RESTORES: [Kind; 2] = [Kind::RestoreFailed, Kind::RestoreLate];

const ALL: [&[Kind]; 6] = [
    &OF_CHECKS,
    &OF_STORED_FILES,
    &OF_ACTIVITY_LOGS,
    &OF_SERVERS,
    &OF_RESTORES,
    &[
        Kind::SecurityLogWaits,
        Kind::DeletionWaits,
        Kind::CompanyOverdue,
        Kind::EmergencyAccess,
    ],
];

impl Kind {
    /// The stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::FilesWait => "files_wait",
            Self::ScannerSilent => "scanner_silent",
            Self::SignaturesOld => "signatures_old",
            Self::FileChanged => "file_changed",
            Self::ChecksLate => "checks_late",
            Self::VirusStored => "virus_stored",
            Self::LogChanged => "log_changed",
            Self::LogUnchecked => "log_unchecked",
            Self::LogNotStamped => "log_not_stamped",
            Self::SecurityLogWaits => "security_log_waits",
            Self::DeletionWaits => "deletion_waits",
            Self::CompanyOverdue => "company_overdue",
            Self::MailWaits => "mail_waits",
            Self::QueueWaits => "queue_waits",
            Self::JobFailed => "job_failed",
            Self::DiskFull => "disk_full",
            Self::ClockOff => "clock_off",
            Self::EmergencyAccess => "emergency_access",
            Self::RestoreFailed => "restore_failed",
            Self::RestoreLate => "restore_late",
        }
    }

    /// When it starts: the subject, and what to do.
    const fn starts(self) -> (&'static str, &'static str) {
        match self {
            Self::FilesWait => (
                "Files are waiting to be checked",
                "At least one file has waited more than 15 minutes for its security check. Nothing was let through. Look at the scan worker, its queue and its failed jobs.",
            ),
            Self::ScannerSilent => (
                "The virus scanner does not answer",
                "The scan worker has had no answer from the virus scanner for more than 15 minutes, or is down itself. Files wait and nothing is let through. Look at the worker and at the scanner's container.",
            ),
            Self::SignaturesOld => (
                "The virus scanner's signatures are old",
                "They are more than 48 hours old. When they are 7 days old, files are no longer checked and wait. Look at the updater's container.",
            ),
            Self::FileChanged => (
                "A stored file is not what was stored",
                "At least one stored file changed or is gone. Treat it as a security incident until it is explained, and follow the fixity procedure. The command fixity:report says which company, and the worker's log which file.",
            ),
            Self::ChecksLate => (
                "Stored files are not being checked",
                "At least one stored file was not compared with what was stored, or not shown to the virus scanner again, for more than 90 days. Look at the scan worker, its failed jobs and the commands fixity:report and viruses:report.",
            ),
            Self::VirusStored => (
                "A virus was found in a stored file",
                "The virus scanner found one in at least one file that passed when it arrived. It is given out no more, and its company's admins were told. The command viruses:report says which company, and the worker's log which file and which virus. A file the scanner is wrong about comes back by itself once its signatures are corrected.",
            ),
            Self::LogChanged => (
                "An Activity log is not as it was written",
                "At least one company's Activity log was changed, or entries of it are gone. Treat it as a security incident. Keep the database and its backups as they are, and run the command activity:verify: it says which company, from which entry on, and why.",
            ),
            Self::LogUnchecked => (
                "An Activity log could not be checked",
                "The nightly check of at least one company's Activity log did not finish, or its fingerprint could not be kept outside the database. Run the command activity:verify --keep: it says for which company, and why.",
            ),
            Self::LogNotStamped => (
                "Fingerprints of Activity logs get no time-stamp",
                "The time-stamp authority gave none for the last fingerprint of at least one company's Activity log. The fingerprint is kept all the same, and the next one covers what this one does. Run the command activity:verify --keep once the authority answers: it adds the time-stamp that is missing. If it stays away for days, choose another in TIMESTAMP_URL.",
            ),
            Self::SecurityLogWaits => (
                "The Security log is not being copied",
                "At least one row of our Security log has waited more than 15 minutes for its copy outside the database. Run the command security:copy: it says why.",
            ),
            Self::DeletionWaits => (
                "Permanent deletes are not being kept outside the database",
                "At least one permanent delete has waited more than 15 minutes for its entry in the ledger. A restore from backup would bring back what was deleted. Run the command ledger:copy: it says why.",
            ),
            Self::CompanyOverdue => (
                "A company that left is still there",
                "The 30 days in which a company that left can read its records are over since 5 days, and we promise to delete them within 7. The staff console says which company. Follow the exit procedure.",
            ),
            Self::MailWaits => (
                "Emails are not being sent",
                "At least one email has waited more than 15 minutes, and our alerts wait behind it: only this one is sent another way. People get no invitations and no password links. Look at the web server's mail worker and at the mail provider.",
            ),
            Self::QueueWaits => (
                "Nobody works on a queue",
                "At least one job has waited more than 6 hours. The command server:status says in which queue. Look at that queue's worker.",
            ),
            Self::JobFailed => (
                "A job failed for good",
                "At least one job was tried as often as it may be and failed in the last 24 hours. The command queue:failed says which, and the worker's log why. queue:retry runs it again once the cause is gone.",
            ),
            Self::DiskFull => (
                "A server's disk is nearly full",
                "At least 85 percent of it is used. The command server:status says on which server. Nothing is lost yet: make room before files can no longer be checked.",
            ),
            Self::ClockOff => (
                "A server's clock is wrong",
                "It is more than a second away from the database's. The command server:status says on which server. Sign-in codes stop working and times are recorded wrong when it grows. Look at that server's time service.",
            ),
            Self::EmergencyAccess => (
                "Emergency access to a company was given",
                "Two of our staff agreed that one of them reads in a company without an admin's yes, for one hour. Its admins got an email. The staff console says who, where and why. If you don't know of an incident, end the access and treat it as one.",
            ),
            Self::RestoreFailed => (
                "A backup did not come back whole",
                "The last check of a restored copy failed: our newest backup of the database or of the files may be of no use. Recordant itself is not affected. The web server's log says why, under recordant-restore-check. Find the cause and have the check done again: the restore procedure says how.",
            ),
            Self::RestoreLate => (
                "Backups were not tried for 40 days",
                "No restored copy of the database, or of the files, passed its check for 40 days, so nobody knows whether a backup would come back. Look in AWS Backup at the restore testing plan and its jobs, and on the web server at the log of recordant-restore-check.",
            ),
        }
    }

    /// When it is over.
    const fn ends(self) -> &'static str {
        match self {
            Self::FilesWait => "Files are being checked again",
            Self::ScannerSilent => "The virus scanner answers again",
            Self::SignaturesOld => "The virus scanner has new signatures",
            Self::FileChanged => "Every stored file is what was stored again",
            Self::ChecksLate => "Stored files are being checked again",
            Self::VirusStored => "No stored file has a virus any more",
            Self::LogChanged => "Every Activity log is as it was written again",
            Self::LogUnchecked => "Every Activity log was checked again",
            Self::LogNotStamped => "Fingerprints of Activity logs get their time-stamp again",
            Self::SecurityLogWaits => "The Security log is being copied again",
            Self::DeletionWaits => "Permanent deletes are kept outside the database again",
            Self::CompanyOverdue => "Every company that left was deleted",
            Self::MailWaits => "Emails are being sent again",
            Self::QueueWaits => "Every queue is worked on again",
            Self::JobFailed => "No job has failed for good since yesterday",
            Self::DiskFull => "Every server's disk has room again",
            Self::ClockOff => "Every server's clock is right again",
            Self::EmergencyAccess => "The emergency access to a company is over",
            Self::RestoreFailed => "A backup came back whole again",
            Self::RestoreLate => "Backups were tried again",
        }
    }
}

/// What is wrong at this moment.
async fn wrong(companies: &[Ulid]) -> laravel::Result<Vec<Kind>> {
    let now = laravel::now().timestamp().as_second();
    let (long_ago, old) = (now - LONGEST_WAIT, now - OLDEST_SIGNATURES);
    let imported = now - LONGEST_WAIT_OF_AN_IMPORT;
    let mut wrong = Vec::new();
    for &company in companies {
        let waits: Option<bool> = tenancy::within(company, async |tx| {
            db::query!(
                tx,
                "SELECT EXISTS (SELECT 1 FROM uploads u
                                WHERE u.document_id IS NULL AND u.status = 'quarantined'
                                  AND u.updated_at < to_timestamp({long_ago})
                                  AND (u.updated_at < to_timestamp({imported})
                                       OR NOT EXISTS (SELECT 1 FROM import_files f
                                                      WHERE f.company_id = u.company_id AND f.upload_id = u.id)))"
            )
            .scalar()
            .await
        })
        .await?;
        if waits == Some(true) {
            wrong.push(Kind::FilesWait);
            break;
        }
    }
    let scanner = db::query!(
        "SELECT answered_at < to_timestamp({long_ago}) AS silent,
                signatures_made_at < to_timestamp({old}) AS old
         FROM scanner_reports"
    )
    .select()
    .await?;
    for row in &scanner {
        if row.try_get("silent")? {
            wrong.push(Kind::ScannerSilent);
        }
        if row.try_get("old")? {
            wrong.push(Kind::SignaturesOld);
        }
    }
    Ok(wrong)
}

/// Compare what is wrong with what we were told, and tell the difference.
/// The scheduler runs this every minute.
///
/// # Errors
///
/// Returns the database's or the queue's error. What could not be told is
/// told by the next run.
pub async fn look(to: &Recipients, companies: &[Ulid]) -> laravel::Result<()> {
    compare(to, &OF_CHECKS, &wrong(companies).await?).await
}

/// The same for the regular checks of stored files (W5.3, D-196): whether
/// one failed, whether one is late and whether one has a virus (W16.8), in
/// this order and in any company. The scheduler runs this every hour.
///
/// # Errors
///
/// As [`look`].
pub async fn look_at_stored_files(to: &Recipients, wrong: [bool; 3]) -> laravel::Result<()> {
    let wrong: Vec<Kind> = wrong
        .into_iter()
        .zip(OF_STORED_FILES)
        .filter_map(|(is, kind)| is.then_some(kind))
        .collect();
    compare(to, &OF_STORED_FILES, &wrong).await
}

/// The same for the Activity logs (W5.2, D-197): whether one is broken,
/// whether the check of one was not finished and whether a digest has no
/// time-stamp (W11.6), in this order. The scheduler runs this every night.
///
/// # Errors
///
/// As [`look`].
pub async fn look_at_activity_logs(to: &Recipients, wrong: [bool; 3]) -> laravel::Result<()> {
    let wrong: Vec<Kind> = wrong
        .into_iter()
        .zip(OF_ACTIVITY_LOGS)
        .filter_map(|(is, kind)| is.then_some(kind))
        .collect();
    compare(to, &OF_ACTIVITY_LOGS, &wrong).await
}

/// The same for the copy of our Security log (W5.5, D-198). The scheduler
/// runs this every minute.
///
/// # Errors
///
/// As [`look`].
pub async fn look_at_the_security_log(to: &Recipients) -> laravel::Result<()> {
    let since = laravel::now().timestamp().as_second() - LONGEST_WAIT;
    let waits: Option<bool> = db::query!("SELECT security_copy_waits(to_timestamp({since}))")
        .scalar()
        .await?;
    one(to, Kind::SecurityLogWaits, waits == Some(true)).await
}

/// The same for the ledger of permanent deletes (W7.4, D-199).
///
/// # Errors
///
/// As [`look`].
pub async fn look_at_the_ledger(to: &Recipients) -> laravel::Result<()> {
    let since = laravel::now().timestamp().as_second() - LONGEST_WAIT;
    let waits: Option<bool> = db::query!("SELECT deletion_waits(to_timestamp({since}))")
        .scalar()
        .await?;
    one(to, Kind::DeletionWaits, waits == Some(true)).await
}

/// The same for companies that left (W7.3, D-200). The scheduler runs this
/// every day.
///
/// # Errors
///
/// As [`look`].
pub async fn look_at_who_left(to: &Recipients) -> laravel::Result<()> {
    one(to, Kind::CompanyOverdue, leaving::one_is_overdue().await?).await
}

/// The same for emergency access to a company (W9.1, D-234). Asked when it
/// is given, and every five minutes, which tells that it is over.
///
/// # Errors
///
/// As [`look`].
pub async fn look_at_emergencies(to: &Recipients) -> laravel::Result<()> {
    one(to, Kind::EmergencyAccess, support::emergency_now().await?).await
}

/// The same for the checks of restored copies (W7.5, D-255). Asked after each
/// check, and every five minutes, which tells when none comes any more.
///
/// # Errors
///
/// As [`look`].
pub async fn look_at_restores(to: &Recipients) -> laravel::Result<()> {
    let (failed, late) = restore_checks::trouble().await?;
    let wrong: Vec<Kind> = [failed, late]
        .into_iter()
        .zip(OF_RESTORES)
        .filter_map(|(is, kind)| is.then_some(kind))
        .collect();
    compare(to, &OF_RESTORES, &wrong).await
}

/// The same for our servers and their queues (W7.6, D-208). The scheduler
/// runs this every five minutes.
///
/// # Errors
///
/// As [`look`].
pub async fn look_at_the_servers(to: &Recipients) -> laravel::Result<()> {
    let trouble = servers::trouble().await?;
    let wrong: Vec<Kind> = [
        (trouble.mail_waits, Kind::MailWaits),
        (trouble.queue_waits, Kind::QueueWaits),
        (trouble.job_failed, Kind::JobFailed),
        (trouble.disk_full, Kind::DiskFull),
        (trouble.clock_off, Kind::ClockOff),
    ]
    .into_iter()
    .filter_map(|(is, kind)| is.then_some(kind))
    .collect();
    compare(to, &OF_SERVERS, &wrong).await
}

/// What is wrong now that we were told of, and since when: the oldest first.
///
/// # Errors
///
/// Returns the database's error.
pub async fn lasting() -> laravel::Result<Vec<(&'static str, i64)>> {
    let rows = db::query!(
        "SELECT kind, extract(epoch FROM since)::bigint AS since FROM alerts ORDER BY alerts.since, kind"
    )
    .select()
    .await?;
    let mut lasting = Vec::new();
    for row in &rows {
        let name: String = row.try_get("kind")?;
        let kind = ALL.into_iter().flatten().find(|kind| kind.name() == name);
        if let Some(kind) = kind {
            lasting.push((kind.starts().0, row.try_get("since")?));
        }
    }
    Ok(lasting)
}

/// Send everyone a test, at once and not through the queue, and say how many
/// they are.
///
/// # Errors
///
/// Returns the mail provider's error.
pub async fn try_out(to: &Recipients) -> laravel::Result<usize> {
    tell(
        to,
        "This is a test of our alerts",
        "Nothing is wrong. Say that it reached you, and whether you would have seen it at night.",
        laravel::now().timestamp().as_second(),
        By::Now,
    )
    .await?;
    Ok(to.iter().count())
}

async fn one(to: &Recipients, kind: Kind, wrong: bool) -> laravel::Result<()> {
    let kind = [kind];
    compare(to, &kind, if wrong { &kind } else { &[] }).await
}

async fn compare(to: &Recipients, kinds: &[Kind], wrong: &[Kind]) -> laravel::Result<()> {
    for &kind in kinds {
        let name = kind.name();
        let row = db::query!(
            "SELECT extract(epoch FROM since)::bigint AS since, extract(epoch FROM told_at)::bigint AS told
             FROM alerts WHERE kind = {name}"
        )
        .select_one()
        .await?;
        let known: Option<(i64, i64)> = match row {
            Some(row) => Some((row.try_get("since")?, row.try_get("told")?)),
            None => None,
        };
        let by = By::of(kind);
        let now = laravel::now().timestamp().as_second();
        match (known, wrong.contains(&kind)) {
            (None, true) => {
                let (subject, what) = kind.starts();
                tracing::error!(kind = name, "{subject}");
                tell(to, subject, what, now, by).await?;
                db::query!(
                    "INSERT INTO alerts (kind, since, told_at)
                     VALUES ({name}, to_timestamp({now}), to_timestamp({now})) ON CONFLICT DO NOTHING"
                )
                .insert()
                .await?;
            }
            (Some((since, told)), true) if now - told >= AGAIN => {
                let (subject, what) = kind.starts();
                tracing::error!(kind = name, "Still: {subject}");
                let what = format!("{what} It started on {}.", manila(since));
                tell(to, &format!("Still: {subject}"), &what, now, by).await?;
                db::query!("UPDATE alerts SET told_at = to_timestamp({now}) WHERE kind = {name}")
                    .update()
                    .await?;
            }
            (Some((since, _)), false) => {
                let subject = kind.ends();
                tracing::warn!(kind = name, "{subject}");
                let what = format!("It had started on {}.", manila(since));
                tell(to, subject, &what, now, by).await?;
                db::query!("DELETE FROM alerts WHERE kind = {name}")
                    .delete()
                    .await?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// How an email goes out.
#[derive(Clone, Copy)]
enum By {
    /// The mail queue, which tries again when the provider does not answer.
    Queue,
    /// At once: when the queue itself is what is wrong.
    Now,
}

impl By {
    const fn of(kind: Kind) -> Self {
        match kind {
            Kind::MailWaits => Self::Now,
            _ => Self::Queue,
        }
    }
}

async fn tell(to: &Recipients, subject: &str, what: &str, now: i64, by: By) -> laravel::Result<()> {
    for address in to.iter() {
        let email = Alert {
            subject: subject.to_owned(),
            what: what.to_owned(),
            at: manila(now),
        };
        match by {
            By::Queue => {
                mail::to(address).queue(email).await?;
            }
            By::Now => {
                mail::to(address).send(email).await?;
            }
        }
    }
    Ok(())
}
