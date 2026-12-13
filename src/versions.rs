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
//! This is the one place that records a Version (Semgrep:
//! `recordant.versions-only-through-their-writer`): it needs the receipt that
//! the file is already in storage ("object before row", D-075), and the
//! database gives the number from the Document's counter, so a number is
//! never used twice. The database refuses a Version without its Original
//! file, and at commit an Original file without its Version.

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::validation::invalid;

use crate::access::{self, Level};
use crate::activity::{self, Event};
use crate::storage::Stored;

/// A Version just recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version {
    pub id: Ulid,
    pub number: i32,
}

/// Record the next Version of `document`, with its Original file, inside the
/// company's transaction.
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
) -> laravel::Result<Version> {
    // The Original file first: the Version checks for it as it is written,
    // while the company is set, and the file's reference to its Version is
    // checked at commit (migration 0021).
    let id = str::ulid();
    let (key, sha256, size, media_type) = (
        original.key(),
        original.sha256(),
        original.size(),
        original.media_type(),
    );
    db::query!(
        tx,
        "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename)
         VALUES ({company}, {id}, {key}, {sha256}, {size}, {media_type}, {filename})"
    )
    .insert()
    .await?;
    let number: Option<i32> = db::query!(
        tx,
        "INSERT INTO versions (company_id, id, document_id, created_by)
         VALUES ({company}, {id}, {document}, {created_by})
         RETURNING number"
    )
    .scalar()
    .await?;
    let number = number.ok_or_else(|| laravel::Error::msg("the new Version has no number"))?;

    Ok(Version { id, number })
}

/// A Version's state (W2.2, D-150, D-037, D-038).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// What withdrawing a Version that is not the Official one is told.
pub const ONLY_THE_OFFICIAL: &str = "Only the Official Version can be withdrawn.";

#[derive(db::FromRow)]
struct StateRow {
    version_id: Ulid,
    number: i32,
    state: String,
}

/// A Version's state among its Document's, held for a change.
struct Held {
    number: i32,
    state: State,
    /// The Document's Official Version, if it has one: its id and number.
    official: Option<(Ulid, i32)>,
}

/// Lock the states of `document`'s Versions, in one order, so that changes
/// to one Document take turns and each reads the states as they now are;
/// then give `version`'s and the Document's Official.
async fn hold(tx: &mut Transaction<'_>, document: Ulid, version: Ulid) -> laravel::Result<Held> {
    let rows = db::query!(
        tx,
        "SELECT s.version_id, v.number, s.state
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
    let (number, state) = rows
        .iter()
        .find(|row| row.version_id == version)
        .and_then(|row| Some((row.number, State::from_name(&row.state)?)))
        .ok_or_else(|| laravel::Error::msg("the Version has no known state"))?;
    Ok(Held {
        number,
        state,
        official,
    })
}

/// The Document a Version belongs to; a 404 for none in this company.
async fn document_of(tx: &mut Transaction<'_>, version: Ulid) -> laravel::Result<Ulid> {
    let document: Option<Ulid> =
        db::query!(tx, "SELECT document_id FROM versions WHERE id = {version}")
            .scalar()
            .await?;
    match document {
        Some(document) => Ok(document),
        None => laravel::abort!(404),
    }
}

/// Mark `version` Official, with an optional note: from Draft, or again
/// from Superseded or Withdrawn (a restore). The Document's current Official
/// becomes Superseded. Each Version changed gets its Activity log entry.
/// Returns the Folder the Document is in.
///
/// # Errors
///
/// 404 when the person cannot open the Document (or it is not filed), 403
/// without Manage on its Folder, a validation error on `version` when it is
/// already the Official one, or the database's error.
pub async fn mark_official(
    company: Ulid,
    actor: i64,
    version: Ulid,
    note: Option<&str>,
) -> laravel::Result<Ulid> {
    access::within(company, actor, async |tx, gate| {
        let document = document_of(tx, version).await?;
        let folder = gate.document(tx, document, Level::Manage).await?;
        let Held {
            number,
            state: old,
            official,
        } = hold(tx, document, version).await?;
        if old == State::Official {
            invalid!(version => ALREADY_OFFICIAL);
        }
        // Its row is held, so this changes it; the database refuses a move
        // it does not allow, and supersedes the current Official.
        db::query!(
            tx,
            "UPDATE version_states SET state = 'official', reason = NULL WHERE version_id = {version}"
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
        };
        activity::record(tx, company, Some(actor), &event).await?;
        Ok(folder)
    })
    .await
}

/// Withdraw `version`, the Document's Official, with a reason and an
/// optional note; the Document then has no Official. Returns the Folder the
/// Document is in.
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
        let document = document_of(tx, version).await?;
        let folder = gate.document(tx, document, Level::Manage).await?;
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
        Ok(folder)
    })
    .await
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
    };
    activity::record(tx, company, Some(actor), &event).await
}
