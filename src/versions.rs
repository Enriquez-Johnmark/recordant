//! Versions and their Original files (W2.1, D-149). A Version is one
//! numbered state of a Document's content and never changes; its Original
//! file is the file as received, kept unchanged.
//!
//! A Version's state lives beside it (W2.2, D-150): Draft, Official,
//! Superseded or Withdrawn, at most one Official per Document. Only Manage
//! holders mark a Version Official (which also restores a Superseded or
//! Withdrawn one) or withdraw the Official, with a reason; the database
//! refuses every other move, and each Version changed gets its Activity log
//! entry in the same transaction. A later Version starts as a Draft and
//! records the number of the Official it was added against (`based_on`).
//!
//! Its revision label and issue status live beside it too (W2.6, D-157):
//! [`label`] changes them, and they say nothing about its state.
//!
//! A Version that is not Official can go to Trash and back (W2.10, D-155),
//! keeping its state; in Trash it is a 404 to everything else here.
//! `src/trash.rs` lists what is in Trash and deletes it permanently.
//!
//! This is the one place that records a Version (Semgrep:
//! `recordant.versions-only-through-their-writer`): it needs the receipt that
//! the file is already in storage ("object before row", D-075), and the
//! database gives the number from the Document's counter, so a number is
//! never used twice. The database refuses a Version without its Original
//! file, and at commit an Original file without its Version.

use std::collections::HashMap;

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};

use crate::access::{self, Level};
use crate::activity::{self, Event, Who};
use crate::approvals::{self, Approval, OnDocument};
use crate::captures::Capture;
use crate::document_types;
use crate::fixity::Checked;
use crate::previews::{self, Preview};
use crate::quarantine::Unchecked;
use crate::reading::{self, HowRead};
use crate::searchable::{self, Copy};
use crate::signatures;
use crate::storage::Stored;
use crate::unlocking::{self, Unlocked};

/// A Version just recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version {
    pub id: Ulid,
    pub number: i32,
}

/// Record the next Version of `document`, with its Original file and how that
/// arrived, inside the company's transaction.
///
/// # Errors
///
/// Returns the database's error: no such Document in this company, or a
/// refused write.
pub async fn add(
    tx: &mut Transaction<'_>,
    company: Ulid,
    document: Ulid,
    original: &Stored,
    filename: &str,
    created_by: Option<i64>,
    capture: Option<&Capture>,
) -> laravel::Result<Version> {
    // The Original file first: the Version checks for it as it is written,
    // while the company is set, and the file's reference to its Version is
    // checked at commit (migration 0021).
    let id = str::ulid();
    let (key, sha256, size, media_type, marks) = (
        original.key(),
        original.sha256(),
        original.size(),
        original.media_type(),
        original.marks(),
    );
    let unchecked = marks.unchecked.map(Unchecked::name);
    let signature = marks.signature.map(signatures::State::name);
    hold_file(tx, key).await?;
    db::query!(
        tx,
        "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename, digitally_signed, signature_state, unchecked)
         VALUES ({company}, {id}, {key}, {sha256}, {size}, {media_type}, {filename}, {marks.digitally_signed}, {signature}, {unchecked})"
    )
    .insert()
    .await?;
    let (channel, sent_from) = capture
        .map(|capture| (&capture.channel, &capture.sent_from))
        .unzip();
    let number: Option<i32> = db::query!(
        tx,
        "INSERT INTO versions (company_id, id, document_id, created_by, channel, sent_from)
         VALUES ({company}, {id}, {document}, {created_by}, {channel}, {sent_from})
         RETURNING number"
    )
    .scalar()
    .await?;
    let number = number.ok_or_else(|| laravel::Error::msg("the new Version has no number"))?;

    Ok(Version { id, number })
}

/// Hold the file at `key` until the transaction ends: recording a Version
/// that names it and removing it after a permanent delete take turns, so a
/// file is never removed under a Version being recorded (W2.10, D-155).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn hold_file(tx: &mut Transaction<'_>, key: &str) -> laravel::Result<()> {
    db::query!(
        tx,
        "SELECT pg_advisory_xact_lock(hashtextextended('recordant.file:' || {key}::text, 0))"
    )
    .statement()
    .await?;
    Ok(())
}

/// A Version's state (W2.2, D-150, D-037, D-038).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Not the official one yet: every Version starts here.
    Draft,
    /// The one the company relies on; at most one per Document.
    Official,
    /// Was Official until another Version was marked Official.
    Superseded,
    /// Was Official until withdrawn, with a reason.
    Withdrawn,
}

impl State {
    /// Every state.
    pub const ALL: [Self; 4] = [
        Self::Draft,
        Self::Official,
        Self::Superseded,
        Self::Withdrawn,
    ];

    /// The stored name (`version_states.state`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Official => "official",
            Self::Superseded => "superseded",
            Self::Withdrawn => "withdrawn",
        }
    }

    /// The state with this stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.name() == name)
    }
}

/// What marking the Official Version Official again is told.
pub const ALREADY_OFFICIAL: &str = "This Version is already the Official one.";

/// What marking one Official is told that lacks the approval its Document
/// type asks for (W10.1, D-233).
pub const NEEDS_APPROVAL: &str =
    "This Version is not approved. Say why it becomes Official without approval.";

/// What withdrawing a Version that is not the Official one is told.
pub const ONLY_THE_OFFICIAL: &str = "Only the Official Version can be withdrawn.";

/// What moving the Official Version to Trash alone is told (D-155).
pub const OFFICIAL_STAYS: &str =
    "This is the Official Version. Withdraw it first, or move the whole Document to Trash.";

/// What moving a Document's last Version to Trash alone is told (D-155).
pub const LAST_STAYS: &str = "This is the only Version of the Document that is not in Trash. Move the whole Document to Trash instead.";

/// What a Version is marked with (W2.6, D-157, D-035). Neither label has to
/// do with its state.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Labels {
    /// The company's own name for this revision, such as "Rev B".
    pub revision_label: Option<String>,
    /// One of the issue statuses its Document type has, such as "For
    /// Construction".
    pub issue_status: Option<String>,
}

/// What an issue status the Document's type does not have is told.
pub const NO_SUCH_STATUS: &str = "Choose the issue status from the list.";

#[derive(db::FromRow)]
struct StateRow {
    version_id: Ulid,
    number: i32,
    revision_label: Option<String>,
    issue_status: Option<String>,
    state: String,
    in_trash: bool,
    created_by: Option<i64>,
}

/// A Version's state among its Document's, held for a change.
struct Held {
    number: i32,
    state: State,
    labels: Labels,
    in_trash: bool,
    created_by: Option<i64>,
    /// Another Version of the Document is outside Trash.
    others: bool,
    /// The Document's Official Version, if it has one: its id and number.
    official: Option<(Ulid, i32)>,
}

/// Lock the states of `document`'s Versions, in one order, so that changes
/// to one Document take turns and each reads the states as they now are;
/// then give `version`'s and the Document's Official.
async fn hold(tx: &mut Transaction<'_>, document: Ulid, version: Ulid) -> laravel::Result<Held> {
    let rows = db::query!(
        tx,
        "SELECT s.version_id, v.number, s.revision_label, s.issue_status, s.state, s.trashed_at IS NOT NULL AS in_trash, v.created_by
         FROM version_states s
         JOIN versions v ON v.company_id = s.company_id AND v.id = s.version_id
         WHERE s.document_id = {document}
         ORDER BY s.version_id
         FOR UPDATE OF s"
    )
    .select_as::<StateRow>()
    .await?;
    let official = rows
        .iter()
        .find(|row| row.state == State::Official.name())
        .map(|row| (row.version_id, row.number));
    // Every Version has a state the database knows (a trigger adds it, a
    // check names the four).
    let (row, state) = rows
        .iter()
        .find(|row| row.version_id == version)
        .and_then(|row| Some((row, State::from_name(&row.state)?)))
        .ok_or_else(|| laravel::Error::msg("the Version has no known state"))?;
    Ok(Held {
        number: row.number,
        state,
        labels: Labels {
            revision_label: row.revision_label.clone(),
            issue_status: row.issue_status.clone(),
        },
        in_trash: row.in_trash,
        created_by: row.created_by,
        others: rows
            .iter()
            .any(|other| other.version_id != version && !other.in_trash),
        official,
    })
}

/// [`hold`] for `version`, which is not in Trash: its number and state.
///
/// # Errors
///
/// 404 when it is in Trash, or the database's error.
pub(crate) async fn hold_outside_trash(
    tx: &mut Transaction<'_>,
    document: Ulid,
    version: Ulid,
) -> laravel::Result<(i32, State)> {
    let held = hold(tx, document, version).await?;
    if held.in_trash {
        laravel::abort!(404)
    }
    Ok((held.number, held.state))
}

/// Lock the states of every Version of `document`, as [`hold`] does.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn hold_all(tx: &mut Transaction<'_>, document: Ulid) -> laravel::Result<()> {
    db::query!(
        tx,
        "SELECT version_id FROM version_states WHERE document_id = {document}
         ORDER BY version_id FOR UPDATE"
    )
    .select()
    .await?;
    Ok(())
}

/// The Document a Version belongs to, for a Version in Trash or for one
/// that is not; a 404 for the other kind, or for none in this company.
pub(crate) async fn document_of(
    tx: &mut Transaction<'_>,
    version: Ulid,
    in_trash: bool,
) -> laravel::Result<Ulid> {
    let document: Option<Ulid> = db::query!(
        tx,
        "SELECT document_id FROM version_states
         WHERE version_id = {version} AND (trashed_at IS NOT NULL) = {in_trash}"
    )
    .scalar()
    .await?;
    match document {
        Some(document) => Ok(document),
        None => laravel::abort!(404),
    }
}

/// Move `version` to Trash. The Document's Official stays, and so does its
/// last Version outside Trash. Returns the Document.
///
/// # Errors
///
/// 404 when the person cannot open the Document, or it or the Version is in
/// Trash already; 403 unless they manage its Folder, or contribute there and
/// the Version is a Draft they added; a validation error on `version` for the
/// Official or the last one; or the database's error.
pub async fn trash(company: Ulid, actor: i64, version: Ulid) -> laravel::Result<Ulid> {
    set_trashed(company, actor, version, true).await
}

/// Take `version` out of Trash, in the state it had. Returns the
/// Document.
///
/// # Errors
///
/// 404 when the person cannot open the Document, when the Version is not in
/// Trash, or when the whole Document is (it comes back first); 403 as for
/// [`trash`]; or the database's error.
pub async fn restore(company: Ulid, actor: i64, version: Ulid) -> laravel::Result<Ulid> {
    set_trashed(company, actor, version, false).await
}

/// Mark `version` as in Trash, where it is not, for a permanent delete that
/// is done again in the same transaction after a restore (W7.4, D-199).
/// Someone has to have moved it there: whoever added it, or anyone.
///
/// # Errors
///
/// Returns the database's error, which refuses the Official Version and the
/// last one left.
pub async fn trash_again(tx: &mut Transaction<'_>, version: Ulid) -> laravel::Result<()> {
    db::query!(
        tx,
        "UPDATE version_states s SET trashed_at = now(),
                trashed_by = coalesce((SELECT v.created_by FROM versions v WHERE v.id = s.version_id),
                                      (SELECT min(user_id) FROM memberships /* deactivated_at: either */))
         WHERE s.version_id = {version} AND s.trashed_at IS NULL"
    )
    .update()
    .await?;
    Ok(())
}

async fn set_trashed(
    company: Ulid,
    actor: i64,
    version: Ulid,
    trashed: bool,
) -> laravel::Result<Ulid> {
    access::within(company, actor, async |tx, gate| {
        let document = document_of(tx, version, !trashed).await?;
        let folder = gate.document(tx, document, Level::Contribute).await?;
        let held = hold(tx, document, version).await?;
        if held.in_trash == trashed {
            // Someone else moved it a moment ago.
            laravel::abort!(404)
        }
        // Contribute covers a Draft they added themselves (D-053, D-098).
        if held.state != State::Draft || held.created_by != Some(actor) {
            gate.folder(tx, folder, Level::Manage).await?;
        }
        if trashed && held.state == State::Official {
            invalid!(version => OFFICIAL_STAYS);
        }
        if trashed && !held.others {
            invalid!(version => LAST_STAYS);
        }
        let by = trashed.then_some(actor);
        db::query!(
            tx,
            "UPDATE version_states
             SET trashed_at = CASE WHEN {trashed} THEN now() END, trashed_by = {by}
             WHERE version_id = {version}"
        )
        .update()
        .await?;
        let event = Event::VersionTrashed {
            version,
            number: held.number,
            trashed,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        Ok(document)
    })
    .await
}

/// Mark `version` Official, with an optional note: from Draft, or again
/// from Superseded or Withdrawn (a restore). The Document's current Official
/// becomes Superseded. Each Version changed gets its Activity log entry.
/// One whose Document type has approval steps needs their approval first
/// (W10.1, D-233), or [`mark_unapproved`]. Returns the Document.
///
/// # Errors
///
/// 404 when the person cannot open the Document (or it is not filed), 403
/// without Manage on its Folder, a validation error on `version` when it is
/// already the Official one and on `reason` when it lacks approval and
/// nothing says why, or the database's error.
pub async fn mark_official(
    company: Ulid,
    actor: i64,
    version: Ulid,
    note: Option<&str>,
) -> laravel::Result<Ulid> {
    mark(company, actor, version, note, None).await
}

/// [`mark_official`], and for a Version that lacks the approval its type asks
/// for, the reason why it is made Official without it: its entry and the
/// Version say so (W10.1, D-233).
///
/// # Errors
///
/// As [`mark_official`].
pub async fn mark_unapproved(
    company: Ulid,
    actor: i64,
    version: Ulid,
    note: Option<&str>,
    reason: &str,
) -> laravel::Result<Ulid> {
    mark(company, actor, version, note, Some(reason)).await
}

async fn mark(
    company: Ulid,
    actor: i64,
    version: Ulid,
    note: Option<&str>,
    unapproved: Option<&str>,
) -> laravel::Result<Ulid> {
    access::within(company, actor, async |tx, gate| {
        let document = document_of(tx, version, false).await?;
        gate.document(tx, document, Level::Manage).await?;
        let Held {
            number,
            state: old,
            official,
            in_trash,
            ..
        } = hold(tx, document, version).await?;
        if in_trash {
            laravel::abort!(404)
        }
        if old == State::Official {
            invalid!(version => ALREADY_OFFICIAL);
        }
        let document_type = gate.type_of(tx, document).await?;
        let lacks = approvals::lacks_approval(tx, document_type, version).await?;
        if lacks && unapproved.is_none() {
            invalid!(reason => NEEDS_APPROVAL);
        }
        let unapproved = unapproved.filter(|_| lacks);
        approvals::stop(tx, company, actor, version).await?;
        // Its row is held, so this changes it; the database refuses a move
        // it does not allow, and supersedes the current Official.
        db::query!(
            tx,
            "UPDATE version_states SET state = 'official', reason = NULL, unapproved = {lacks} WHERE version_id = {version}"
        )
        .update()
        .await?;
        if let Some((superseded, was)) = official {
            let event = Event::VersionSuperseded {
                version: superseded,
                number: was,
                by: number,
            };
            activity::record(tx, company, Some(actor), &event).await?;
        }
        let event = Event::VersionMarkedOfficial {
            version,
            number,
            old,
            note,
            unapproved,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        Ok(document)
    })
    .await
}

/// Withdraw `version`, the Document's Official, with a reason and an
/// optional note; the Document then has no Official. Returns the Document.
///
/// # Errors
///
/// 404 when the person cannot open the Document, 403 without Manage on its
/// Folder, a validation error on `version` when it is not the Official one,
/// or the database's error.
pub async fn withdraw(
    company: Ulid,
    actor: i64,
    version: Ulid,
    reason: &str,
    note: Option<&str>,
) -> laravel::Result<Ulid> {
    access::within(company, actor, async |tx, gate| {
        let document = document_of(tx, version, false).await?;
        gate.document(tx, document, Level::Manage).await?;
        let Held { number, state, .. } = hold(tx, document, version).await?;
        if state != State::Official {
            invalid!(version => ONLY_THE_OFFICIAL);
        }
        db::query!(
            tx,
            "UPDATE version_states SET state = 'withdrawn', reason = {reason} WHERE version_id = {version}"
        )
        .update()
        .await?;
        let event = Event::VersionWithdrawn {
            version,
            number,
            reason,
            note,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        Ok(document)
    })
    .await
}

/// Labels as a form sent them: `None` for one it left out, which stays, and
/// `Some(None)` for one it sent blank, which is cleared.
#[derive(Clone, Copy, Debug, Default)]
pub struct SentLabels<'a> {
    pub revision_label: Option<Option<&'a str>>,
    pub issue_status: Option<Option<&'a str>>,
}

/// Change the labels of `version`. One Activity log entry holds the old and
/// new ones; a save that changes nothing writes nothing. Returns the
/// Document.
///
/// # Errors
///
/// 404 when the person cannot open the Document, or the Version is in Trash;
/// 403 unless they contribute to its Folder, and manage it when the Version
/// is no longer a Draft; a validation error on `issue_status` for one the
/// Document's type does not have, unless the Version has it already; or the
/// database's error.
pub async fn label(
    company: Ulid,
    actor: i64,
    version: Ulid,
    sent: SentLabels<'_>,
) -> laravel::Result<Ulid> {
    access::within(company, actor, async |tx, gate| {
        let document = document_of(tx, version, false).await?;
        let folder = gate.document(tx, document, Level::Contribute).await?;
        let held = hold(tx, document, version).await?;
        if held.in_trash {
            laravel::abort!(404)
        }
        if held.state != State::Draft {
            gate.folder(tx, folder, Level::Manage).await?;
        }
        let old = held.labels;
        let changed = |sent: Option<Option<&str>>, before: &Option<String>| match sent {
            None => before.clone(),
            Some(text) => text.map(str::to_owned),
        };
        let new = Labels {
            revision_label: changed(sent.revision_label, &old.revision_label),
            issue_status: changed(sent.issue_status, &old.issue_status),
        };
        if new == old {
            return Ok(document);
        }
        // One it has may stay though the type no longer has it.
        if new.issue_status != old.issue_status
            && let Some(status) = &new.issue_status
            && !statuses(tx, document).await?.contains(status)
        {
            invalid!(issue_status => NO_SUCH_STATUS);
        }
        db::query!(
            tx,
            "UPDATE version_states
             SET revision_label = {new.revision_label}, issue_status = {new.issue_status}
             WHERE version_id = {version}"
        )
        .update()
        .await?;
        let event = Event::VersionLabelsChanged {
            version,
            number: held.number,
            old: &old,
            new: &new,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        Ok(document)
    })
    .await
}

/// The issue statuses the type of the filed Document `document` has.
async fn statuses(tx: &mut Transaction<'_>, document: Ulid) -> laravel::Result<Vec<String>> {
    let document_type = match access::details(tx, document).await? {
        Some(details) => document_types::named(tx, details.document_type_id).await?,
        None => None,
    };
    Ok(document_type.map_or_else(Vec::new, |t| t.issue_statuses))
}

/// Label Version 1 of `document` as it is filed (W2.6), in the filing's
/// transaction, after the Document is marked filed. The filing's own entry
/// holds the labels.
///
/// # Errors
///
/// An error when the Document has no Version 1 that is a Draft, or the
/// database's error; either way the filing rolls back.
pub async fn file_with_labels(
    tx: &mut Transaction<'_>,
    document: Ulid,
    labels: &Labels,
) -> laravel::Result<()> {
    if *labels == Labels::default() {
        return Ok(());
    }
    let labelled = db::query!(
        tx,
        "UPDATE version_states s
         SET revision_label = {labels.revision_label}, issue_status = {labels.issue_status}
         FROM versions v
         WHERE v.company_id = s.company_id AND v.id = s.version_id
           AND s.document_id = {document} AND v.number = 1 AND s.state = 'draft'"
    )
    .update()
    .await?;
    if labelled != 1 {
        return Err(laravel::Error::msg(
            "the Document has no Version 1 to label",
        ));
    }
    Ok(())
}

/// Make Version 1 of `document` Official as it is filed (D-036, D-150), in
/// the filing's transaction, after the Document is marked filed.
///
/// # Errors
///
/// An error when the Document has no Version 1 that is a Draft, or the
/// database's error; either way the filing rolls back.
pub async fn file_as_official(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    document: Ulid,
) -> laravel::Result<()> {
    let version: Option<Ulid> = db::query!(
        tx,
        "UPDATE version_states s SET state = 'official'
         FROM versions v
         WHERE v.company_id = s.company_id AND v.id = s.version_id
           AND s.document_id = {document} AND v.number = 1 AND s.state = 'draft'
         RETURNING s.version_id"
    )
    .scalar()
    .await?;
    let version = version
        .ok_or_else(|| laravel::Error::msg("the Document has no Version 1 to mark Official"))?;
    let event = Event::VersionMarkedOfficial {
        version,
        number: 1,
        old: State::Draft,
        note: None,
        unapproved: None,
    };
    // That it was filed is the news.
    activity::record_untold(tx, company, Some(actor), &event).await
}

/// The Original file of a Version, as the Document page names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OriginalFile {
    pub name: String,
    /// In bytes.
    pub size: i64,
    pub media_type: String,
    /// `password` or `unfinished` when it was let in without being checked
    /// completely (W3.3, D-193); none for every other.
    pub unchecked: Option<String>,
    /// The virus found in it since it arrived (W14.7, W16.8): then nobody is
    /// given it.
    pub virus: Option<String>,
    /// When it was last compared with what was stored; none before the first
    /// time, in the night after it arrived (W5.3, D-196).
    pub checked: Option<Checked>,
    /// How many of its pages can be searched, when it has more than we read
    /// (W4.3, D-203); none for every other.
    pub first_pages: Option<i32>,
    /// The pages where the reader was unsure, so that search misses words on
    /// them, and whether it found no word at all (W9.4, D-211).
    pub hard_pages: Vec<i32>,
    pub no_words: bool,
    /// How it stands with its searchable copy (W9.5, D-213); none when it
    /// can have none.
    pub copy: Option<Copy>,
    /// What is shown of it (W3.6, D-192); none before its turn, or when
    /// nobody could look into it.
    pub preview: Option<Preview>,
    /// How it stands with the copy that opens without its password (W14.7,
    /// D-219); none for a file that has none, or that we cannot unlock.
    pub unlock: Option<Unlocked>,
}

/// The Official Version, as someone with View sees it (D-053, D-158):
/// nothing that tells of another Version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Official {
    pub file: OriginalFile,
    pub number: i32,
    pub labels: Labels,
    /// When it was added, in UTC (`2026-12-22T09:00:00Z`).
    pub added_at: String,
    /// `signed` when the PDF holds a digital signature, `not_checked` when
    /// nobody looked (W2.11, D-159).
    pub signature: Option<String>,
    /// It was made Official without the approval its type asks for (W10.1).
    pub unapproved: bool,
}

/// One of a Document's Versions, as someone who contributes sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Row {
    pub id: Ulid,
    pub file: OriginalFile,
    pub number: i32,
    pub state: String,
    pub labels: Labels,
    /// When it was added, in UTC.
    pub added_at: String,
    pub added_by: Who,
    /// By which way it came and from what device (W3.7, D-247); none for one
    /// that came before that was kept. Someone with View is told neither
    /// this nor who added it.
    pub capture: Option<Capture>,
    /// Which pages of a scan it is, when it was split off one (W14.4, D-249).
    pub of_scan: Option<String>,
    /// The number of the Official it was added against (D-150).
    pub based_on: Option<i32>,
    /// A Draft added against another Official than the one there is now, or
    /// none: what it leaves out may matter (W9.2, D-039).
    pub out_of_date: bool,
    /// Why it was withdrawn, while it is.
    pub reason: Option<String>,
    /// How it came to be Official or Withdrawn, when someone made it so.
    pub marked: Option<Marked>,
    /// As [`Official::signature`].
    pub signature: Option<String>,
    /// The first Version before it that is the same file (W3.8, D-194).
    pub same_as: Option<i32>,
    /// It is Official without the approval its type asks for (W10.1, D-233).
    pub unapproved: bool,
    /// How its approval stands; none while nobody asked for it.
    pub approval: Option<Approval>,
    pub can: Can,
}

/// What the person may do to one Version, by the rules [`mark_official`],
/// [`withdraw`], [`label`] and [`trash`] hold to; each of them checks again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Can {
    /// Mark it Official, which restores a Superseded or Withdrawn one.
    pub mark: bool,
    /// Marking it takes a reason, as it is not approved (W10.1).
    pub mark_unapproved: bool,
    /// Ask for its approval, stop asking, and approve or reject it.
    pub ask: bool,
    pub cancel: bool,
    pub approve: bool,
    pub withdraw: bool,
    pub label: bool,
    pub trash: bool,
    /// Have its text read again (W4.3): for a company admin who manages the
    /// Folder. The page says so; nothing here knows who is one.
    pub read_again: bool,
    /// Make its evidence pack (W11.5), if their role downloads and exports.
    pub evidence: bool,
}

impl Can {
    /// For someone holding `level`; `own` when they added the Version, and
    /// `others` when the Document has another outside Trash.
    fn new(level: Level, state: &str, own: bool, others: bool) -> Self {
        let manages = level >= Level::Manage;
        let (draft, official) = (
            state == State::Draft.name(),
            state == State::Official.name(),
        );
        Self {
            mark: manages && !official,
            mark_unapproved: false,
            ask: false,
            cancel: false,
            approve: false,
            withdraw: manages && official,
            label: manages || (draft && level >= Level::Contribute),
            trash: (manages || (draft && own && level >= Level::Contribute)) && !official && others,
            read_again: false,
            evidence: manages,
        }
    }

    /// What they may do about its approval (W10.1), as [`approvals`] holds
    /// to.
    fn approving(mut self, level: Level, row: &SeenRow, all: &OnDocument) -> Self {
        let state = all.approvals.get(&row.id).map(|one| one.state.as_str());
        let lacks = all.needed && row.state != State::Official.name() && state != Some("approved");
        self.mark_unapproved = self.mark && lacks;
        self.ask = lacks && state != Some("open");
        self.cancel =
            state == Some("open") && (level >= Level::Manage || all.asked.contains(&row.id));
        self.approve = all.theirs.contains(&row.id);
        self
    }
}

/// Who gave a Version the state it has, when, and what they noted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Marked {
    pub by: Who,
    /// In UTC.
    pub at: String,
    pub note: Option<String>,
}

#[derive(db::FromRow)]
struct SeenRow {
    id: Ulid,
    filename: String,
    size_bytes: i64,
    media_type: String,
    number: i32,
    state: String,
    revision_label: Option<String>,
    issue_status: Option<String>,
    added_at: String,
    created_by: Option<i64>,
    added_by: Option<String>,
    based_on: Option<i32>,
    reason: Option<String>,
    marked_at: Option<String>,
    marked_by_id: Option<i64>,
    marked_by: Option<String>,
    note: Option<String>,
    signature: Option<String>,
    unchecked: Option<String>,
    virus: Option<String>,
    checked_at: Option<String>,
    sound: bool,
    unapproved: bool,
    sha256: String,
    channel: Option<String>,
    sent_from: Option<String>,
    of_scan: Option<String>,
}

type About = (HowRead, Option<Copy>, Option<Unlocked>, Option<Preview>);
type Read = HashMap<Ulid, About>;

async fn how_read(tx: &mut Transaction<'_>, rows: &[SeenRow]) -> laravel::Result<Read> {
    let versions: Vec<Ulid> = rows.iter().map(|row| row.id).collect();
    let copies = searchable::of(tx, &versions).await?;
    let mut unlocked = unlocking::of(tx, &versions).await?;
    let mut shown = previews::of(tx, &versions).await?;
    let mut read = reading::how_read(tx, &versions).await?;
    Ok(versions
        .into_iter()
        .map(|version| {
            let about = (
                read.remove(&version).unwrap_or_default(),
                copies.get(&version).copied(),
                unlocked.remove(&version),
                shown.remove(&version),
            );
            (version, about)
        })
        .collect())
}

/// The Official Version of `document`, for someone with View.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn official_of(
    tx: &mut Transaction<'_>,
    document: Ulid,
) -> laravel::Result<Option<Official>> {
    let mut rows = seen(tx, document).await?;
    rows.retain(|row| row.state == State::Official.name());
    let mut read = how_read(tx, &rows).await?;
    Ok(rows
        .into_iter()
        .map(|row| (read.remove(&row.id).unwrap_or_default(), row))
        .map(|((read, copy, unlock, preview), row)| Official {
            file: OriginalFile {
                name: row.filename,
                size: row.size_bytes,
                media_type: row.media_type,
                unchecked: row.unchecked,
                virus: row.virus,
                checked: row.checked_at.map(|at| Checked {
                    at,
                    sound: row.sound,
                }),
                first_pages: read.first_pages,
                hard_pages: read.hard_pages,
                no_words: read.no_words,
                copy,
                preview,
                unlock: unlock.map(Unlocked::for_a_reader),
            },
            number: row.number,
            labels: Labels {
                revision_label: row.revision_label,
                issue_status: row.issue_status,
            },
            added_at: row.added_at,
            signature: row.signature,
            unapproved: row.unapproved,
        })
        .next())
}

/// Every Version of `document` outside Trash, the newest first, for `actor`,
/// who holds `level`, Contribute or Manage, on its Folder.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn all_of(
    tx: &mut Transaction<'_>,
    document: Ulid,
    document_type: Ulid,
    actor: i64,
    level: Level,
) -> laravel::Result<Vec<Row>> {
    let rows = seen(tx, document).await?;
    let mut approving = approvals::of_document(tx, actor, document, document_type).await?;
    let mut read = how_read(tx, &rows).await?;
    let others = rows.len() > 1;
    let official = rows
        .iter()
        .find(|row| row.state == State::Official.name())
        .map(|row| row.number);
    // Newest first, so the oldest of each content stays.
    let first: HashMap<String, i32> = rows
        .iter()
        .map(|row| (row.sha256.clone(), row.number))
        .collect();
    Ok(rows
        .into_iter()
        .map(|row| (read.remove(&row.id).unwrap_or_default(), row))
        .map(|((read, copy, unlock, preview), row)| Row {
            same_as: first.get(&row.sha256).copied().filter(|n| *n < row.number),
            can: Can::new(level, &row.state, row.created_by == Some(actor), others)
                .approving(level, &row, &approving),
            approval: approving.approvals.remove(&row.id),
            unapproved: row.unapproved,
            out_of_date: row.state == State::Draft.name() && row.based_on != official,
            id: row.id,
            file: OriginalFile {
                name: row.filename,
                size: row.size_bytes,
                media_type: row.media_type,
                unchecked: row.unchecked,
                virus: row.virus,
                checked: row.checked_at.map(|at| Checked {
                    at,
                    sound: row.sound,
                }),
                first_pages: read.first_pages,
                hard_pages: read.hard_pages,
                no_words: read.no_words,
                copy,
                preview,
                unlock,
            },
            number: row.number,
            state: row.state,
            labels: Labels {
                revision_label: row.revision_label,
                issue_status: row.issue_status,
            },
            added_at: row.added_at,
            capture: Capture::from_stored(row.channel, row.sent_from),
            of_scan: row.of_scan,
            added_by: Who::new(row.created_by, row.added_by),
            based_on: row.based_on,
            signature: row.signature,
            reason: row.reason,
            marked: row.marked_at.map(|at| Marked {
                by: Who::new(row.marked_by_id, row.marked_by),
                at,
                note: row.note,
            }),
        })
        .collect())
}

/// Who gave an Official or Withdrawn Version its state comes from its last
/// such entry in the Activity log, which is where that history is (D-150);
/// one filed as Official has none.
async fn seen(tx: &mut Transaction<'_>, document: Ulid) -> laravel::Result<Vec<SeenRow>> {
    db::query!(
        tx,
        "SELECT v.id, o.filename, o.size_bytes, o.media_type, v.number, s.state, s.revision_label, s.issue_status,
                to_char(v.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS added_at,
                v.created_by, u.name AS added_by, v.based_on, s.reason,
                to_char(m.occurred_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS marked_at,
                m.actor_id AS marked_by_id, mu.name AS marked_by, m.note,
                CASE WHEN o.digitally_signed THEN coalesce(o.signature_state, 'signed')
                     WHEN o.media_type = 'application/pdf' AND o.digitally_signed IS NULL THEN 'not_checked'
                END AS signature, o.unchecked, virus_in_file(v.company_id, v.id) AS virus, o.sha256,
                (SELECT to_char(max(f.checked_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
                 FROM fixity_checks f
                 WHERE f.company_id = v.company_id AND f.version_id = v.id) AS checked_at,
                file_is_sound(v.company_id, v.id) AS sound,
                s.unapproved AND s.state = 'official' AS unapproved, v.channel,
                CASE WHEN v.channel = 'portal'
                         THEN (SELECT w.name || ' (' || w.email || ')' FROM outside_people w
                               WHERE w.company_id = v.company_id AND w.id = v.sent_from)
                         WHEN v.channel = 'link'
                         THEN coalesce((SELECT k.for_whom FROM upload_links k
                                        WHERE k.company_id = v.company_id AND k.id = v.sent_from), 'someone')
                         WHEN v.channel = 'email'
                         THEN coalesce((SELECT w.from_email FROM mail_messages w
                                        WHERE w.company_id = v.company_id AND w.id = v.sent_from), 'an address that is not kept any more')
                         ELSE v.sent_from END AS sent_from,
                (SELECT p.pages FROM uploads pu
                 JOIN scan_parts p ON p.company_id = pu.company_id AND p.upload_id = pu.id
                 WHERE pu.company_id = v.company_id AND pu.document_id = v.document_id
                   AND pu.for_document_id IS NULL AND v.number = 1) AS of_scan
         FROM versions v
         JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
         JOIN version_states s ON s.company_id = v.company_id AND s.version_id = v.id
         LEFT JOIN users u ON u.id = v.created_by
         LEFT JOIN LATERAL (
             SELECT l.occurred_at, l.actor_id, p.payload ->> 'note' AS note
             FROM activity_log l
             LEFT JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
             WHERE l.company_id = v.company_id AND l.subject_type = 'version' AND l.subject_id = v.id
               AND l.action = CASE s.state WHEN 'official' THEN 'version.marked_official'
                                           WHEN 'withdrawn' THEN 'version.withdrawn' END
             ORDER BY l.occurred_at DESC, l.id DESC
             LIMIT 1
         ) m ON true
         LEFT JOIN users mu ON mu.id = m.actor_id
         WHERE v.document_id = {document} AND s.trashed_at IS NULL
         ORDER BY v.number DESC"
    )
    .select_as::<SeenRow>()
    .await
}
