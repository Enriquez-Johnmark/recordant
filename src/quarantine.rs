//! Files that did not pass the checks (W3.3, D-047, D-048, D-193). Nothing
//! leaves quarantine without a clean verdict of the scanner but what someone
//! let through by name:
//!
//! * A file that opens only with a password, or that the scanner could not
//!   look into completely, is **held**. An admin of the company accepts the
//!   risk or refuses the file. An accepted one says for good that it was not
//!   checked ([`Unchecked`]), and nothing is made from it.
//! * A file with a **virus** is refused, and its sender and the company's
//!   admins get an email. For 30 days our staff can let that one file
//!   through (`upload:release`), when the scanner is wrong.
//!
//! Both are for one content: the scan job (`jobs::ScanUpload`), which checks
//! the file again, compares its hash.

use laravel::db::{self, Transaction};
use laravel::mail;
use laravel::str::Ulid;
use serde::Serialize;

use crate::access;
use crate::activity::{self, Event};
use crate::confidential::{self, Recipient};
use crate::jobs::ScanUpload;
use crate::mail::{VirusFound, manila};
use crate::reentry::Reentered;
use crate::tenancy;

/// How long a refused or held file stays in quarantine, in days (D-047).
pub const DAYS_KEPT: i64 = 30;

/// What the sender of a file with a virus reads.
pub const VIRUS: &str = "A virus was found in this file, so nobody can open it. Your admins have been told. If you are sure it is safe, they can ask us to look at it within 30 days.";
/// What they read when an admin did not accept it.
const REFUSED: &str =
    "An admin decided not to keep this file, because it couldn't be checked completely.";
/// And when no admin decided in time.
pub const NOBODY_DECIDED: &str = "No admin decided about this file within 30 days.";

/// Why a file could not be checked completely.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unchecked {
    /// It opens only with a password (D-048).
    Password,
    /// It is too large, or packed too deeply, for the scanner.
    Unfinished,
}

impl Unchecked {
    /// The stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::Unfinished => "unfinished",
        }
    }

    /// What its sender reads while it is held.
    #[must_use]
    pub const fn held(self) -> &'static str {
        match self {
            Self::Password => {
                "This file opens only with a password, so it can't be checked for viruses. An admin decides whether to keep it."
            }
            Self::Unfinished => {
                "This file is too large or packed too deeply to be checked completely. An admin decides whether to keep it."
            }
        }
    }
}

/// A held file an admin decides about.
#[derive(Debug, Serialize, db::FromRow)]
pub struct Held {
    pub id: Ulid,
    pub filename: String,
    pub size_bytes: i64,
    pub uploader: String,
    pub created_at: String,
    /// `password` or `unfinished`.
    pub held_for: String,
    #[serde(skip)]
    pub sha256: String,
}

/// What an admin decides about a held file.
pub enum Decision {
    /// Keep it, though it was not checked completely. Asks for the password
    /// again: from then on anyone in the company may be given it.
    Accept(Reentered),
    Refuse,
}

/// Decide about the held file `upload`, and give its name.
///
/// # Errors
///
/// 404 when it is not held, or not one this admin may know of.
pub async fn decide(
    tx: &mut Transaction<'_>,
    company: Ulid,
    admin: i64,
    upload: Ulid,
    decision: Decision,
) -> laravel::Result<String> {
    let Some(file) = access::held_uploads(tx, admin)
        .await?
        .into_iter()
        .find(|file| file.id == upload)
    else {
        laravel::abort!(404);
    };
    let accepted = matches!(decision, Decision::Accept(_));
    let (status, by, reason) = match decision {
        Decision::Accept(_) => ("quarantined", Some(admin), None),
        Decision::Refuse => ("rejected", None, Some(REFUSED)),
    };
    let decided = db::query!(
        tx,
        "UPDATE uploads SET status = {status}, accepted_by = {by}, reject_reason = {reason}, updated_at = now()
         WHERE id = {upload} AND status = 'held'"
    )
    .update()
    .await?;
    if decided == 0 {
        // Another admin was first.
        laravel::abort!(404);
    }
    let event = Event::HeldUploadDecided {
        upload,
        filename: &file.filename,
        held_for: &file.held_for,
        accepted,
        sha256: &file.sha256,
    };
    activity::record(tx, company, Some(admin), &event).await?;
    if accepted {
        // It is checked once more, now knowing what was accepted.
        ScanUpload {
            company_id: company,
            upload_id: upload,
        }
        .dispatch()
        .await?;
    }
    Ok(file.filename)
}

/// Let through the file `upload` of `company`, which the scanner takes for a
/// virus and our staff does not, for `reason`. False when there is no such
/// file any more.
///
/// # Errors
///
/// Returns the database's error.
pub async fn release(company: Ulid, upload: Ulid, reason: &str) -> laravel::Result<bool> {
    let oldest = laravel::now().timestamp().as_second() - DAYS_KEPT * 24 * 60 * 60;
    tenancy::within(company, async |tx| {
        let released = db::query!(
            tx,
            "UPDATE uploads SET status = 'quarantined', released_at = now(), reject_reason = NULL, updated_at = now()
             WHERE id = {upload} AND status = 'rejected' AND virus IS NOT NULL AND cleared_at IS NULL
               AND updated_at > to_timestamp({oldest})
             RETURNING filename, virus"
        )
        .select()
        .await?;
        let Some(row) = released.first() else {
            return Ok(false);
        };
        let (filename, virus): (String, String) = (row.try_get("filename")?, row.try_get("virus")?);
        let event = Event::UploadReleased {
            upload,
            filename: &filename,
            virus: &virus,
            reason,
        };
        activity::record(tx, company, None, &event).await?;
        ScanUpload {
            company_id: company,
            upload_id: upload,
        }
        .dispatch()
        .await?;
        Ok(true)
    })
    .await
}

/// A file with a virus nobody was told of yet.
#[derive(db::FromRow)]
struct Untold {
    id: Ulid,
    virus: String,
    sender_id: i64,
    sender: String,
    sender_email: String,
    /// They still work in the company.
    active: bool,
    at: i64,
}

/// Tell the sender and the company's admins of each virus found since the
/// last time. The scan worker holds no address and sends no mail (D-189), so
/// the web server's scheduler does this, every minute.
///
/// An email names no file: its name may tell of a Folder that an admin
/// cannot open, and an inbox is not ours. The mark comes after the emails, so
/// a failure in between sends one twice and never leaves one out.
///
/// # Errors
///
/// Returns the database's or the queue's error; the next run tries again.
pub async fn tell_of_viruses(company: Ulid) -> laravel::Result<()> {
    let (untold, admins, name) = tenancy::within(company, async |tx| {
        let untold = db::query!(
            tx,
            "SELECT u.id, u.virus, usr.id AS sender_id, usr.name AS sender, usr.email AS sender_email,
                    EXISTS (SELECT 1 FROM memberships m
                            WHERE m.user_id = u.user_id AND m.deactivated_at IS NULL) AS active,
                    extract(epoch FROM u.created_at)::bigint AS at
             FROM uploads u
             JOIN users usr ON usr.id = u.user_id
             WHERE u.document_id IS NULL AND u.status = 'rejected' AND u.virus IS NOT NULL AND u.told_at IS NULL
             ORDER BY u.id"
        )
        .select_as::<Untold>()
        .await?;
        if untold.is_empty() {
            return Ok((untold, Vec::new(), String::new()));
        }
        let name: Option<String> = db::query!(tx, "SELECT name FROM companies").scalar().await?;
        Ok((untold, confidential::admins(tx).await?, name.unwrap_or_default()))
    })
    .await?;
    for file in untold {
        let mut told: Vec<Recipient> = admins.clone();
        if file.active && !told.iter().any(|person| person.id == file.sender_id) {
            told.push(Recipient {
                id: file.sender_id,
                name: file.sender.clone(),
                email: file.sender_email,
            });
        }
        for person in told {
            let email = VirusFound {
                name: person.name.clone(),
                sender: file.sender.clone(),
                own: person.id == file.sender_id,
                company: name.clone(),
                virus: file.virus.clone(),
                at: manila(file.at),
            };
            mail::to((person.email.as_str(), person.name.as_str()))
                .queue(email)
                .await?;
        }
        tenancy::within(company, async |tx| {
            db::query!(
                tx,
                "UPDATE uploads SET told_at = now() WHERE id = {file.id}"
            )
            .update()
            .await
        })
        .await?;
    }
    Ok(())
}
