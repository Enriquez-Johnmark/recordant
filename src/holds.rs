//! Legal hold (W11.2, D-073, D-235): what an admin puts on hold can be
//! deleted by nobody, an admin included, until one releases it.
//!
//! - A hold covers Documents, Folders with all that is in them, and all that
//!   is linked to a Contact or a Project. The database keeps the list of the
//!   Documents it reached (`held_documents`), adds to it whatever is filed,
//!   moved or linked there later, and refuses to delete any of them, whoever
//!   asks. What is here only says so in words first.
//! - Storage refuses too: [`HoldFiles`], on the worker, locks each of their
//!   Original files.
//! - Only admins learn of a hold: anyone else is told [`ASK_AN_ADMIN`], and
//!   moving to Trash works as ever, since nothing leaves it by itself.

use std::collections::HashMap;

use laravel::db::{self, Transaction};
use laravel::prelude::*;
use laravel::str::{self, Ulid};
use laravel::validation::{InvalidInput, invalid};
use serde::{Deserialize, Serialize};

use crate::access::{self, Gate, Level};
use crate::activity::{self, Event};
use crate::folders;
use crate::forms::{blank, line, lines};
use crate::jobs::HoldFiles;
use crate::links::To;
use crate::merges;
use crate::reentry::Reentered;
use crate::tenancy;

pub const NAME_TAKEN: &str = "A hold of that name is in force already.";
pub const ON_IT_ALREADY: &str = "That is on this hold already.";
pub const CHOOSE: &str = "Choose what to put on hold.";
pub const LIMIT: &str = "A hold can have at most 200 things. Place another one.";
/// What an admin is told who would erase something on hold.
pub const ERASES_NOTHING: &str =
    "This is on legal hold, so nothing of it can be erased. Release the hold first.";
/// What someone else is told who would delete it.
pub const ASK_AN_ADMIN: &str = "This can’t be deleted now. A company admin can tell you why.";

/// The most things one hold is about.
const MOST: i64 = 200;

/// What a hold can be about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Document,
    Folder,
    Contact,
    Project,
}

impl What {
    const fn name(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Folder => "folder",
            Self::Contact => "contact",
            Self::Project => "project",
        }
    }
}

/// Something to put on hold, as chosen in a form.
#[laravel::input]
#[validate(authenticated)]
pub struct Chosen {
    pub what: What,
    /// Its id, or what was typed when it is none.
    #[serde(default)]
    #[validate(max_length(200))]
    pub id: Option<String>,
}

/// A new hold, as typed.
#[laravel::input]
#[validate(authenticated)]
pub struct Typed {
    #[serde(default)]
    #[validate(max_length(400))]
    pub name: Option<String>,
    #[serde(default)]
    #[validate(max_length(4000))]
    pub reason: Option<String>,
    pub what: What,
    #[serde(default)]
    #[validate(max_length(200))]
    pub id: Option<String>,
}

/// Something on a hold.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Item {
    pub what: What,
    pub id: Ulid,
    /// None for a Document or Folder the reader cannot open.
    pub name: Option<String>,
}

/// A hold, for an admin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Hold {
    pub id: Ulid,
    pub name: String,
    pub reason: String,
    /// None once they have left the company.
    pub placed_by: Option<String>,
    /// In UTC, as the other moment.
    pub placed_at: String,
    pub released: Option<Released>,
    pub items: Vec<Item>,
    /// How many of the Documents on it the reader can open.
    pub documents: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Released {
    pub by: Option<String>,
    pub at: String,
    pub reason: String,
}

/// A hold by its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Named {
    pub id: Ulid,
    pub name: String,
}

/// What a Document's page says of holds, to an admin alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OnDocument {
    /// Those it is on, in whatever way.
    pub on: Vec<Named>,
    /// The others it can be put on.
    pub others: Vec<Named>,
}

#[derive(db::FromRow)]
struct Row {
    id: Ulid,
    name: String,
    reason: String,
    placed_by: Option<String>,
    placed_at: String,
    released_by: Option<String>,
    released_at: Option<String>,
    release_reason: Option<String>,
}

#[derive(db::FromRow)]
struct ItemRow {
    hold_id: Ulid,
    document_id: Option<Ulid>,
    folder_id: Option<Ulid>,
    contact_id: Option<Ulid>,
    project_id: Option<Ulid>,
    name: Option<String>,
}

/// Every hold of the company, those in force first, then the latest, for an
/// admin. Callers have checked `admin`.
///
/// # Errors
///
/// Returns the database's error.
pub async fn all(company: Ulid, admin: i64) -> laravel::Result<Vec<Hold>> {
    tenancy::within(company, async |tx| {
        let rows = db::query!(
            tx,
            "SELECT h.id, h.name, h.reason, p.name AS placed_by, r.name AS released_by, h.release_reason,
                    to_char(h.placed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS placed_at,
                    to_char(h.released_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS released_at
             FROM holds h
             LEFT JOIN users p ON p.id = h.placed_by
             LEFT JOIN users r ON r.id = h.released_by
             ORDER BY h.released_at IS NOT NULL, coalesce(h.released_at, h.placed_at) DESC, h.id DESC"
        )
        .select_as::<Row>()
        .await?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let mut items = items(tx, admin).await?;
        let mut counts = access::on_holds(tx, admin).await?;
        Ok(rows
            .into_iter()
            .map(|row| Hold {
                items: items.remove(&row.id).unwrap_or_default(),
                documents: counts.remove(&row.id).unwrap_or_default(),
                released: row
                    .released_at
                    .zip(row.release_reason)
                    .map(|(at, reason)| Released {
                        by: row.released_by,
                        at,
                        reason,
                    }),
                id: row.id,
                name: row.name,
                reason: row.reason,
                placed_by: row.placed_by,
                placed_at: row.placed_at,
            })
            .collect())
    })
    .await
}

async fn items(tx: &mut Transaction<'_>, admin: i64) -> laravel::Result<HashMap<Ulid, Vec<Item>>> {
    let titles = access::titles_on_holds(tx, admin).await?;
    let folders: HashMap<Ulid, String> = access::folders(tx, admin, Level::View)
        .await?
        .into_iter()
        .map(|folder| (folder.id, folder.path))
        .collect();
    let rows = db::query!(
        tx,
        "SELECT i.hold_id, i.document_id, i.folder_id, i.contact_id, i.project_id,
                CASE WHEN i.contact_id IS NOT NULL THEN c.name ELSE p.name END AS name
         FROM hold_items i
         LEFT JOIN contacts c ON c.company_id = i.company_id AND c.id = i.contact_id
         LEFT JOIN projects p ON p.company_id = i.company_id AND p.id = i.project_id
         ORDER BY i.added_at, i.id"
    )
    .select_as::<ItemRow>()
    .await?;
    let mut by_hold: HashMap<Ulid, Vec<Item>> = HashMap::new();
    for row in rows {
        let (what, id, name) = match (row.document_id, row.folder_id, row.contact_id) {
            (Some(id), _, _) => (What::Document, id, titles.get(&id).cloned()),
            (_, Some(id), _) => (What::Folder, id, folders.get(&id).cloned()),
            (_, _, Some(id)) => (What::Contact, id, row.name),
            _ => {
                let Some(id) = row.project_id else { continue };
                (What::Project, id, row.name)
            }
        };
        by_hold
            .entry(row.hold_id)
            .or_default()
            .push(Item { what, id, name });
    }
    Ok(by_hold)
}

/// Place a hold on what was chosen. Callers have checked `admin`. Gives its
/// id.
///
/// # Errors
///
/// A validation error on what does not fit, 404 for a Document or Folder they
/// cannot open, or the database's error.
pub async fn place(company: Ulid, admin: i64, typed: &Typed) -> laravel::Result<Ulid> {
    let mut errors = InvalidInput::new();
    let mut wrong = |field: &str, message: &str| {
        errors.add(field.to_owned(), message.to_owned());
    };
    if blank(typed.name.as_deref()) {
        wrong("name", "Give the hold a name, such as the case it is for.");
    }
    if blank(typed.reason.as_deref()) {
        wrong(
            "reason",
            "Say why nothing may be deleted. The Activity log keeps the reason.",
        );
    }
    let name = line("name", typed.name.as_deref(), 120, &mut wrong);
    let reason = lines("reason", typed.reason.as_deref(), 1000, &mut wrong);
    let id = chosen_id(typed.id.as_deref());
    if id.is_none() {
        wrong("id", CHOOSE);
    }
    let (Some(name), Some(reason), Some(id), true) = (name, reason, id, errors.is_empty()) else {
        return Err(errors.into());
    };
    let hold = str::ulid();
    access::within(company, admin, async |tx, gate| {
        folders::take_turns(tx, company).await?;
        let on = found(tx, gate, (typed.what, id)).await?;
        let taken: Option<bool> = db::query!(
            tx,
            "SELECT EXISTS (SELECT 1 FROM holds WHERE released_at IS NULL AND lower(name) = lower({name}))"
        )
        .scalar()
        .await?;
        if taken == Some(true) {
            invalid!(name => NAME_TAKEN);
        }
        db::query!(
            tx,
            "INSERT INTO holds (company_id, id, name, reason, placed_by)
             VALUES ({company}, {hold}, {name}, {reason}, {admin})"
        )
        .insert()
        .await?;
        put_on(tx, company, admin, hold, on).await?;
        let event = Event::HoldPlaced {
            hold,
            name: &name,
            reason: &reason,
            on: (on.0.name(), on.1),
        };
        activity::record(tx, company, Some(admin), &event).await
    })
    .await?;
    tell_storage(company).await;
    Ok(hold)
}

/// Put something more on `hold`. Callers have checked `admin`.
///
/// # Errors
///
/// 404 for a hold that is not in force and for what they cannot open; a
/// validation error on `id`; or the database's error.
pub async fn extend(
    company: Ulid,
    admin: i64,
    hold: Ulid,
    (what, id): (What, Option<&str>),
) -> laravel::Result<()> {
    let Some(id) = chosen_id(id) else {
        invalid!(id => CHOOSE);
    };
    access::within(company, admin, async |tx, gate| {
        folders::take_turns(tx, company).await?;
        let name = in_force(tx, hold).await?;
        let on = found(tx, gate, (what, id)).await?;
        let there: Vec<(Option<String>,)> = db::query!(
            tx,
            "SELECT coalesce(document_id, folder_id, contact_id, project_id) FROM hold_items WHERE hold_id = {hold}"
        )
        .select_as()
        .await?;
        let same = on.1.to_string();
        if there.iter().any(|(one,)| one.as_ref() == Some(&same)) {
            invalid!(id => ON_IT_ALREADY);
        }
        if i64::try_from(there.len()).unwrap_or(MOST) >= MOST {
            invalid!(id => LIMIT);
        }
        put_on(tx, company, admin, hold, on).await?;
        let event = Event::HoldExtended {
            hold,
            name: &name,
            on: (on.0.name(), on.1),
        };
        activity::record(tx, company, Some(admin), &event).await
    })
    .await?;
    tell_storage(company).await;
    Ok(())
}

/// Release `hold`: what no other one keeps can be deleted again. Callers have
/// checked `admin`.
///
/// # Errors
///
/// 404 for a hold that is not in force, a validation error on `reason`, or
/// the database's error.
pub async fn release(
    _reentered: &Reentered,
    company: Ulid,
    admin: i64,
    hold: Ulid,
    reason: Option<&str>,
) -> laravel::Result<()> {
    let mut errors = InvalidInput::new();
    let mut wrong = |field: &str, message: &str| {
        errors.add(field.to_owned(), message.to_owned());
    };
    if blank(reason) {
        wrong(
            "reason",
            "Say why it is released. The Activity log keeps the reason.",
        );
    }
    let reason = lines("reason", reason, 1000, &mut wrong);
    let (Some(reason), true) = (reason, errors.is_empty()) else {
        return Err(errors.into());
    };
    tenancy::within(company, async |tx| {
        let name = in_force(tx, hold).await?;
        db::query!(
            tx,
            "UPDATE holds SET released_by = {admin}, release_reason = {reason} WHERE id = {hold}"
        )
        .update()
        .await?;
        let event = Event::HoldReleased {
            hold,
            name: &name,
            reason: &reason,
        };
        activity::record(tx, company, Some(admin), &event).await
    })
    .await?;
    tell_storage(company).await;
    Ok(())
}

fn chosen_id(id: Option<&str>) -> Option<Ulid> {
    id?.trim().parse().ok()
}

/// The name of `hold`, which stays in force until the transaction ends.
async fn in_force(tx: &mut Transaction<'_>, hold: Ulid) -> laravel::Result<String> {
    let name: Option<String> = db::query!(
        tx,
        "SELECT name FROM holds WHERE id = {hold} AND released_at IS NULL FOR UPDATE"
    )
    .scalar()
    .await?;
    match name {
        Some(name) => Ok(name),
        None => laravel::abort!(404),
    }
}

/// What was chosen, when it is there and they can open it. A Contact or
/// Project that was merged is the one that was kept (D-225).
async fn found(
    tx: &mut Transaction<'_>,
    gate: &mut Gate,
    (what, id): (What, Ulid),
) -> laravel::Result<(What, Ulid)> {
    let to = match what {
        What::Document => {
            // One that is being deleted at this moment is waited for, and is
            // then not there.
            access::lock_document(tx, id).await?;
            gate.document(tx, id, Level::View).await?;
            return Ok((what, id));
        }
        What::Folder => {
            gate.folder(tx, id, Level::View).await?;
            return Ok((what, id));
        }
        What::Contact => To::Contact,
        What::Project => To::Project,
    };
    let id = merges::standing(tx, (to, id)).await?;
    let (contact, project) = to.either(id);
    let there: Option<bool> = db::query!(
        tx,
        "SELECT EXISTS (SELECT 1 FROM contacts WHERE id = {contact} AND deleted_at IS NULL)
             OR EXISTS (SELECT 1 FROM projects WHERE id = {project} AND deleted_at IS NULL)"
    )
    .scalar()
    .await?;
    if there != Some(true) {
        invalid!(id => CHOOSE);
    }
    Ok((what, id))
}

/// The database then works out which Documents that reaches.
async fn put_on(
    tx: &mut Transaction<'_>,
    company: Ulid,
    admin: i64,
    hold: Ulid,
    (what, id): (What, Ulid),
) -> laravel::Result<()> {
    let item = str::ulid();
    let only = |this: What| (this == what).then_some(id);
    let (document, folder, contact, project) = (
        only(What::Document),
        only(What::Folder),
        only(What::Contact),
        only(What::Project),
    );
    db::query!(
        tx,
        "INSERT INTO hold_items (company_id, id, hold_id, document_id, folder_id, contact_id, project_id, added_by)
         VALUES ({company}, {item}, {hold}, {document}, {folder}, {contact}, {project}, {admin})"
    )
    .insert()
    .await?;
    Ok(())
}

/// The change is saved, so a job that cannot be sent is only reported: the
/// scheduler finds what is left to do (`holds:lock`).
async fn tell_storage(company: Ulid) {
    if let Err(error) = HoldFiles::of(company).dispatch().await {
        laravel::report(error);
    }
}

/// The holds each of `documents` is on, by name; one on none is not here.
/// For an admin, or to refuse.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn keeping(
    tx: &mut Transaction<'_>,
    documents: &[Ulid],
) -> laravel::Result<HashMap<Ulid, Vec<Named>>> {
    let ids = activity::listed(documents);
    let rows = db::query!(
        tx,
        "SELECT d.document_id, h.id, h.name FROM held_documents d
         JOIN holds h ON h.company_id = d.company_id AND h.id = d.hold_id
         WHERE d.document_id = ANY (string_to_array({ids}, ','))
         ORDER BY lower(h.name), h.id"
    )
    .select_as::<(Ulid, Ulid, String)>()
    .await?;
    let mut found: HashMap<Ulid, Vec<Named>> = HashMap::new();
    for (document, id, name) in rows {
        found.entry(document).or_default().push(Named { id, name });
    }
    Ok(found)
}

/// What a Document's page says to an admin who can open it.
///
/// # Errors
///
/// Returns the database's error.
pub async fn of_document(tx: &mut Transaction<'_>, document: Ulid) -> laravel::Result<OnDocument> {
    let on = keeping(tx, &[document])
        .await?
        .remove(&document)
        .unwrap_or_default();
    let others = db::query!(
        tx,
        "SELECT id, name FROM holds WHERE released_at IS NULL ORDER BY lower(name), id"
    )
    .select_as::<Named>()
    .await?
    .into_iter()
    .filter(|hold| !on.contains(hold))
    .collect();
    Ok(OnDocument { on, others })
}

/// Refuse to delete `document`, or a Version of it, while it is on hold. The
/// database does too, without the names.
///
/// # Errors
///
/// A validation error on `hold`, or the database's error.
pub(crate) async fn refuse_delete(tx: &mut Transaction<'_>, document: Ulid) -> laravel::Result<()> {
    if let Some(on) = keeping(tx, &[document]).await?.remove(&document) {
        invalid!(hold => in_the_way(&on));
    }
    Ok(())
}

fn in_the_way(on: &[Named]) -> String {
    let names: Vec<String> = on.iter().map(|hold| format!("“{}”", hold.name)).collect();
    let (holds, those) = if names.len() == 1 {
        ("the legal hold", "that hold is")
    } else {
        ("the legal holds", "those are")
    };
    let names = match names.as_slice() {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => names.join(""),
    };
    format!("This is on {holds} {names}, so it can’t be deleted until {those} released.")
}

/// What an erasure would take something of (`erasure_is_held`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Erased {
    Contact,
    Fact,
    Comment,
}

/// Whether a hold keeps `id` from being erased.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn keeps(
    tx: &mut Transaction<'_>,
    kind: Erased,
    id: Ulid,
) -> laravel::Result<bool> {
    let kind = match kind {
        Erased::Contact => "contact",
        Erased::Fact => "fact",
        Erased::Comment => "comment",
    };
    let held: Option<bool> =
        db::query!(tx, "SELECT erasure_is_held({kind}, ARRAY[{id}]::varchar[])")
            .scalar()
            .await?;
    Ok(held != Some(false))
}

/// Whether a hold that is in force is about `folder` itself.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn keeps_folder(tx: &mut Transaction<'_>, folder: Ulid) -> laravel::Result<bool> {
    let held: Option<bool> = db::query!(
        tx,
        "SELECT EXISTS (SELECT 1 FROM hold_items i
                        JOIN holds h ON h.company_id = i.company_id AND h.id = i.hold_id
                        WHERE i.folder_id = {folder} AND h.released_at IS NULL)"
    )
    .scalar()
    .await?;
    Ok(held != Some(false))
}

/// The names of the holds in force, for whoever is about to delete the whole
/// company (W7.3).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn names_in_force(tx: &mut Transaction<'_>) -> laravel::Result<Vec<String>> {
    Ok(db::query!(
        tx,
        "SELECT name FROM holds WHERE released_at IS NULL ORDER BY lower(name), id"
    )
    .select_as::<(String,)>()
    .await?
    .into_iter()
    .map(|(name,)| name)
    .collect())
}

/// A hold whose name or reasons have a name someone looks for (W11.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Naming {
    pub id: Ulid,
    pub name: String,
    pub reason: String,
}

/// The holds with one of `naming` in what was typed for them.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn naming(tx: &mut Transaction<'_>, naming: &str) -> laravel::Result<Vec<Naming>> {
    db::query!(
        tx,
        "-- The words once for each hold, and not for each name looked for.
         WITH h AS MATERIALIZED (
             SELECT id, name, concat_ws(E'\\n', reason, release_reason) AS reason,
                    words_of(concat_ws(' ', name, reason, release_reason)) AS words
             FROM holds
         )
         SELECT h.id, h.name, h.reason FROM h
         WHERE EXISTS (SELECT 1 FROM jsonb_array_elements_text({naming}::jsonb) AS a (word)
                       WHERE h.words @@ a.word::tsquery)
         ORDER BY lower(h.name), h.id"
    )
    .select_as::<Naming>()
    .await
}
