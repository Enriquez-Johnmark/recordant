//! Links (W6.3, D-019, D-120, D-179): what a filed Document is to the
//! Contacts and Projects it concerns, each a type from the company's own list
//! such as "Contract of". One Document has as many as it needs, and is kept
//! once.
//!
//! - Whoever can open the Document sees its Links: everyone who works in the
//!   company sees Contacts and Projects already. Adding and removing takes
//!   Contribute on its Folder. A Link gives nobody access (D-093).
//! - When a Contact or Project is deleted its Links stay and say so (D-069).
//!   They can be removed, but it can no longer be chosen.
//! - Each change is one entry on the Document alone. Nothing on a Contact, a
//!   Project or a type says that Documents are linked to it: some of them
//!   may be closed to the reader (D-056). Its page lists and counts the ones
//!   its reader can open ([`documents`], W6.4).
//! - Company admins keep the list of types. One is retired, never deleted.

use laravel::db::{self, Transaction};
use laravel::prelude::*;
use laravel::str::{self, Ulid};
use laravel::time::civil::Date;
use laravel::validation::{InvalidInput, invalid};
use serde::{Deserialize, Serialize};

use crate::access::{self, Gate, Level, LinkedType, Seen};
use crate::activity::{self, Event};
use crate::forms::{blank, line};
use crate::{merges, tenancy};

/// The most Links one Document has.
pub const MOST: usize = 50;
/// The most chosen at once while filing.
pub const MOST_WHILE_FILING: usize = 10;
/// How many Documents a page of a Contact's or Project's list holds.
pub const PER_PAGE: i64 = 50;
/// The most types a company has, retired ones too.
pub const MOST_TYPES: i64 = 50;

/// What was sent for the Contact or Project is none of the company's, or
/// is deleted.
pub const CHOOSE: &str = "Choose one from the list.";
/// The type is retired, for the other kind, or none of the company's.
pub const CHOOSE_TYPE: &str = "Choose how the Document belongs to it.";
pub const ALREADY: &str = "This Document has this Link already.";
pub const TOO_MANY: &str = "A Document has at most 50 Links. Remove one first.";
pub const NAME_TAKEN: &str = "Another Link type has this name. It may be a retired one.";
pub const TOO_MANY_TYPES: &str = "A company has at most 50 Link types. Rename one instead.";
pub const FOR_WHAT: &str = "Choose what it is for.";

/// The two kinds of thing a Document is linked to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum To {
    Contact,
    Project,
}

impl To {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Contact => "contact",
            Self::Project => "project",
        }
    }

    /// `record` as a Contact's or as a Project's: an id, or several.
    pub(crate) fn either<T>(self, record: T) -> (Option<T>, Option<T>) {
        match self {
            Self::Contact => (Some(record), None),
            Self::Project => (None, Some(record)),
        }
    }
}

/// A Link as chosen in a form.
#[laravel::input]
#[validate(authenticated)]
#[derive(Clone)]
pub struct Chosen {
    pub to: To,
    /// The Contact's or Project's id, or what was typed when it is none.
    #[serde(default)]
    #[validate(max_length(200))]
    pub id: Option<String>,
    /// The Link type's id.
    #[serde(default)]
    #[validate(max_length(26))]
    pub link_type: Option<String>,
}

/// A Link of a Document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Linked {
    pub id: Ulid,
    #[serde(skip)]
    type_id: Ulid,
    pub link_type: String,
    /// `contact` or `project`.
    pub to: String,
    pub record_id: Ulid,
    pub name: String,
    /// A Project's own number.
    pub code: Option<String>,
    /// When the Contact or Project was deleted, in UTC.
    pub deleted_at: Option<String>,
}

/// A Link type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct LinkType {
    pub id: Ulid,
    pub name: String,
    pub for_contacts: bool,
    pub for_projects: bool,
    pub retired: bool,
}

impl LinkType {
    pub(crate) const fn is_for(&self, to: To) -> bool {
        match to {
            To::Contact => self.for_contacts,
            To::Project => self.for_projects,
        }
    }
}

/// The Links of `document`, by type and name. Check that the person can open
/// it first.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn of(tx: &mut Transaction<'_>, document: Ulid) -> laravel::Result<Vec<Linked>> {
    db::query!(
        tx,
        // One merged into another is shown as that one, and two Links that
        // are one and the same since then once (W14.13, D-225).
        "SELECT o.* FROM (
             SELECT DISTINCT ON (t.id, coalesce(c.id, p.id))
                    l.id, t.id AS type_id, t.name AS link_type,
                    CASE WHEN l.contact_id IS NULL THEN 'project' ELSE 'contact' END AS to,
                    coalesce(c.id, p.id) AS record_id, coalesce(c.name, p.name) AS name, p.code,
                    to_char(coalesce(c.deleted_at, p.deleted_at) AT TIME ZONE 'UTC',
                            'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS deleted_at
             FROM document_links l
             JOIN link_types t ON t.company_id = l.company_id AND t.id = l.type_id
             LEFT JOIN contacts lc ON lc.company_id = l.company_id AND lc.id = l.contact_id
             LEFT JOIN contacts c ON c.company_id = lc.company_id AND c.id = coalesce(lc.merged_into, lc.id)
             LEFT JOIN projects lp ON lp.company_id = l.company_id AND lp.id = l.project_id
             LEFT JOIN projects p ON p.company_id = lp.company_id AND p.id = coalesce(lp.merged_into, lp.id)
             WHERE l.document_id = {document}
             ORDER BY t.id, coalesce(c.id, p.id), l.id
         ) o
         ORDER BY lower(o.link_type), lower(o.name), o.id"
    )
    .select_as::<Linked>()
    .await
}

/// A Document on the page of a Contact or Project it is linked to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Its {
    pub id: Ulid,
    pub title: String,
    pub type_name: String,
    /// How it belongs: each of its Links' types, in one line.
    pub link_types: String,
    /// The path of its Folder, as far as the person can open it.
    pub folder: String,
    pub reference: Option<String>,
    pub document_date: Option<Date>,
    /// Where it stands in time: its document date or the day it was filed.
    pub day: Date,
    pub expired: bool,
    pub official: bool,
    pub waiting_draft: Option<i32>,
}

/// One page of the Documents linked to a Contact or Project (W6.4, D-180),
/// all of it counted for one person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ItsDocuments {
    pub documents: Vec<Its>,
    /// Every type among them, whatever type the list is narrowed to.
    pub types: Vec<LinkedType>,
    /// The type the list is narrowed to.
    pub document_type: Option<Ulid>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
}

/// The Documents linked to `record` that the person of `gate` can open,
/// newest first, narrowed to `document_type` when there are any of it.
/// `seen` is every Folder they can open; of the types of `checklist` it says
/// how they stand.
///
/// # Errors
///
/// Returns the database's error.
pub async fn documents(
    tx: &mut Transaction<'_>,
    gate: &Gate,
    record: (To, Ulid),
    (seen, checklist): (&[Seen], &[Ulid]),
    document_type: Option<Ulid>,
    page: i64,
) -> laravel::Result<ItsDocuments> {
    let types = gate.linked_types(tx, record, checklist).await?;
    let document_type = document_type.filter(|id| types.iter().any(|one| one.id == *id));
    let total: i64 = types
        .iter()
        .filter(|one| document_type.is_none_or(|id| one.id == id))
        .map(|one| one.documents)
        .sum();
    let page = page.clamp(1, (total - 1).max(0) / PER_PAGE + 1);
    let documents = gate
        .linked(tx, record, document_type, (page, PER_PAGE))
        .await?
        .into_iter()
        .map(|row| Its {
            id: row.id,
            title: row.title,
            type_name: row.type_name,
            link_types: row.link_types,
            folder: seen
                .iter()
                .find(|folder| folder.id == row.folder_id)
                .map(|folder| folder.path.clone())
                .unwrap_or_default(),
            reference: row.reference,
            document_date: row.document_date,
            day: row.day,
            expired: row.expired,
            official: row.official,
            waiting_draft: row.waiting_draft,
        })
        .collect();
    Ok(ItsDocuments {
        documents,
        types,
        document_type,
        total,
        page,
        per_page: PER_PAGE,
    })
}

/// Every Link type of the company, the retired ones last.
///
/// # Errors
///
/// Returns the database's error.
pub async fn types(tx: &mut Transaction<'_>) -> laravel::Result<Vec<LinkType>> {
    db::query!(
        tx,
        "SELECT id, name, for_contacts, for_projects, retired_at IS NOT NULL AS retired
         FROM link_types ORDER BY retired_at IS NOT NULL, lower(name), id"
    )
    .select_as::<LinkType>()
    .await
}

/// The types offered for a new Link.
///
/// # Errors
///
/// Returns the database's error.
pub async fn offered(tx: &mut Transaction<'_>) -> laravel::Result<Vec<LinkType>> {
    let mut types = types(tx).await?;
    types.retain(|one| !one.retired);
    Ok(types)
}

fn ulid(typed: Option<&str>) -> Option<Ulid> {
    typed?.trim().parse().ok()
}

/// Why a Link was not added, and the part of the form it is about.
pub(crate) type Refusal = (&'static str, &'static str);

/// The type and the Contact or Project `chosen` names, held so that neither
/// is retired or deleted before the caller's transaction ends, or why it
/// cannot be linked to.
pub(crate) async fn fitting(
    tx: &mut Transaction<'_>,
    chosen: &Chosen,
) -> laravel::Result<Result<(LinkType, Ulid), Refusal>> {
    let wanted = ulid(chosen.link_type.as_deref());
    // Held before it is read, as a Document type is (D-176).
    if let Some(wanted) = wanted {
        db::query!(
            tx,
            "SELECT id FROM link_types WHERE id = {wanted} FOR SHARE"
        )
        .select()
        .await?;
    }
    let offered = offered(tx).await?;
    let Some(link_type) = offered
        .into_iter()
        .find(|one| Some(one.id) == wanted && one.is_for(chosen.to))
    else {
        return Ok(Err(("link_type", CHOOSE_TYPE)));
    };
    let Some(record) = ulid(chosen.id.as_deref()) else {
        return Ok(Err(("id", CHOOSE)));
    };
    // It may have been merged since it was chosen (D-225).
    let record = merges::standing(tx, (chosen.to, record)).await?;
    let found = match chosen.to {
        To::Contact => {
            db::query!(
                tx,
                "SELECT id FROM contacts WHERE id = {record} AND deleted_at IS NULL FOR SHARE"
            )
        }
        To::Project => {
            db::query!(
                tx,
                "SELECT id FROM projects WHERE id = {record} AND deleted_at IS NULL FOR SHARE"
            )
        }
    };
    if found.select().await?.is_empty() {
        return Ok(Err(("id", CHOOSE)));
    }
    Ok(Ok((link_type, record)))
}

/// Link `document` as `chosen` says and log it. The caller has checked that
/// `actor` may, and holds the Document, so nothing else changes its Links
/// meanwhile. `there` are those it has: one through a duplicate that was
/// merged (D-225) is the same, which the database does not know. One that is
/// being filed has none, and the scan worker, which files too, may read none.
async fn link(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    (document, there): (Ulid, &[Linked]),
    chosen: &Chosen,
) -> laravel::Result<Result<(), Refusal>> {
    let (link_type, record) = match fitting(tx, chosen).await? {
        Ok(fitting) => fitting,
        Err(refusal) => return Ok(Err(refusal)),
    };
    if there
        .iter()
        .any(|one| one.type_id == link_type.id && one.record_id == record)
    {
        return Ok(Err(("id", ALREADY)));
    }
    let (contact, project) = chosen.to.either(record);
    let id = str::ulid();
    let added = db::query!(
        tx,
        "INSERT INTO document_links (company_id, id, document_id, type_id, contact_id, project_id, created_by)
         VALUES ({company}, {id}, {document}, {link_type.id}, {contact}, {project}, {actor})
         ON CONFLICT DO NOTHING"
    )
    .update()
    .await?;
    if added == 0 {
        return Ok(Err(("id", ALREADY)));
    }
    let event = Event::DocumentLinked {
        document,
        link_type: &link_type.name,
        to: chosen.to,
        other: record,
    };
    activity::record(tx, company, Some(actor), &event).await?;
    Ok(Ok(()))
}

/// Link `document` as `chosen` says.
///
/// # Errors
///
/// Returns 404 when the person cannot open the Document, 403 when they have
/// less than Contribute on its Folder, a form error for what does not fit,
/// or the database's error.
pub async fn add(
    company: Ulid,
    actor: i64,
    document: Ulid,
    chosen: &Chosen,
) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        gate.document(tx, document, Level::Contribute).await?;
        let links = of(tx, document).await?;
        if links.len() >= MOST {
            invalid!(id => TOO_MANY);
        }
        if let Err((field, message)) = link(tx, company, actor, (document, &links), chosen).await? {
            let mut errors = InvalidInput::new();
            errors.add(field.to_owned(), message.to_owned());
            return Err(errors.into());
        }
        Ok(())
    })
    .await
}

/// Link a Document that is being filed. An error names the Link by its place
/// in the form: `links.0.id`.
///
/// # Errors
///
/// Returns a form error for what does not fit, or the database's error.
pub(crate) async fn while_filing(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    document: Ulid,
    chosen: &[Chosen],
) -> laravel::Result<()> {
    let mut errors = InvalidInput::new();
    for (place, one) in chosen.iter().enumerate() {
        if let Err((field, message)) = link(tx, company, actor, (document, &[]), one).await? {
            errors.add(format!("links.{place}.{field}"), message.to_owned());
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.into())
    }
}

/// The Link that the file of the Inbox item `document` was sent with (W6.4),
/// while its Contact or Project and its type are still there.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn asked_with(
    tx: &mut Transaction<'_>,
    document: Ulid,
) -> laravel::Result<Option<Chosen>> {
    let asked = db::query!(
        tx,
        "SELECT a.link_type_id, a.contact_id, a.project_id FROM upload_attachments a
         JOIN uploads u ON u.company_id = a.company_id AND u.id = a.upload_id
         WHERE u.document_id = {document}"
    )
    .select_one()
    .await?;
    let Some(asked) = asked else { return Ok(None) };
    let contact: Option<String> = asked.try_get("contact_id")?;
    let project: Option<String> = asked.try_get("project_id")?;
    // A file of an import comes with none (W15.4).
    let Some(link_type) = asked.try_get::<Option<String>>("link_type_id")? else {
        return Ok(None);
    };
    let link = Chosen {
        to: if contact.is_some() {
            To::Contact
        } else {
            To::Project
        },
        id: contact.or(project),
        link_type: Some(link_type),
    };
    Ok(fitting(tx, &link).await?.is_ok().then_some(link))
}

/// Link `document` as `chosen` says, unless it is linked so already.
///
/// # Errors
///
/// Returns a form error for what does not fit, or the database's error.
pub(crate) async fn or_there(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    document: Ulid,
    chosen: &Chosen,
) -> laravel::Result<()> {
    let there = of(tx, document).await?;
    let (field, message) = match link(tx, company, actor, (document, &there), chosen).await? {
        // Counted with the new one: an error takes it back out.
        Ok(()) if of(tx, document).await?.len() > MOST => ("id", TOO_MANY),
        Ok(()) | Err((_, ALREADY)) => return Ok(()),
        Err(refusal) => refusal,
    };
    let mut errors = InvalidInput::new();
    errors.add(field.to_owned(), message.to_owned());
    Err(errors.into())
}

/// Remove the Link `id` of `document`; both ends stay.
///
/// # Errors
///
/// Returns 404 when the person cannot open the Document or it has no such
/// Link, 403 when they have less than Contribute on its Folder, or the
/// database's error.
pub async fn remove(company: Ulid, actor: i64, document: Ulid, id: Ulid) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        gate.document(tx, document, Level::Contribute).await?;
        let found = of(tx, document).await?;
        let Some(linked) = found.into_iter().find(|linked| linked.id == id) else {
            laravel::abort!(404)
        };
        let to = if linked.to == "contact" {
            To::Contact
        } else {
            To::Project
        };
        // Those of one merged into it say the same, and go along (D-225).
        let (contact, project) = to.either(merges::one_subject(tx, (to, linked.record_id)).await?);
        let removed = db::query!(
            tx,
            "DELETE FROM document_links
             WHERE document_id = {document} AND type_id = {linked.type_id}
               AND (contact_id = ANY (string_to_array({contact}, ','))
                    OR project_id = ANY (string_to_array({project}, ',')))"
        )
        .delete()
        .await?;
        if removed == 0 {
            // Someone else was first, and has the entry.
            laravel::abort!(404)
        }
        let event = Event::DocumentUnlinked {
            document,
            link_type: &linked.link_type,
            to,
            other: linked.record_id,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// A type's name as typed, or why it cannot be one.
fn named(typed: Option<&str>) -> laravel::Result<String> {
    let mut errors = InvalidInput::new();
    let mut wrong = |field: &str, message: &str| {
        errors.add(field.to_owned(), message.to_owned());
    };
    let name = line("name", typed, 60, &mut wrong);
    if blank(typed) {
        wrong("name", "Enter the name, such as Contract of.");
    }
    // None whenever something is wrong with it.
    name.ok_or_else(|| errors.into())
}

/// Changes to a company's types take turns, so two cannot take one name.
async fn take_turns(tx: &mut Transaction<'_>, company: Ulid) -> laravel::Result<()> {
    let turn = format!("the Link types of {company}");
    db::query!(
        tx,
        "SELECT pg_advisory_xact_lock(hashtextextended({turn}, 0))"
    )
    .statement()
    .await?;
    Ok(())
}

fn refuse_taken(types: &[LinkType], name: &str, except: Option<Ulid>) -> laravel::Result<()> {
    let same =
        |one: &&LinkType| Some(one.id) != except && one.name.to_lowercase() == name.to_lowercase();
    if types.iter().find(same).is_some() {
        invalid!(name => NAME_TAKEN);
    }
    Ok(())
}

async fn one(tx: &mut Transaction<'_>, id: Ulid) -> laravel::Result<(LinkType, Vec<LinkType>)> {
    let types = types(tx).await?;
    let Some(found) = types.iter().find(|one| one.id == id).cloned() else {
        laravel::abort!(404)
    };
    Ok((found, types))
}

/// Add a Link type, for a company admin: the handler checks the ability.
///
/// # Errors
///
/// A form error for a name that does not fit or is taken, for a type that is
/// for nothing, or past the limit; or the database's error.
pub async fn add_type(
    company: Ulid,
    actor: i64,
    name: Option<&str>,
    for_contacts: bool,
    for_projects: bool,
) -> laravel::Result<String> {
    let name = named(name)?;
    if !for_contacts && !for_projects {
        invalid!(used_for => FOR_WHAT);
    }
    tenancy::within(company, async |tx| {
        take_turns(tx, company).await?;
        let types = types(tx).await?;
        refuse_taken(&types, &name, None)?;
        if i64::try_from(types.len()).unwrap_or(i64::MAX) >= MOST_TYPES {
            invalid!(name => TOO_MANY_TYPES);
        }
        let id = str::ulid();
        db::query!(
            tx,
            "INSERT INTO link_types (company_id, id, name, for_contacts, for_projects, created_by)
             VALUES ({company}, {id}, {name}, {for_contacts}, {for_projects}, {actor})"
        )
        .insert()
        .await?;
        let event = Event::LinkTypeAdded {
            link_type: id,
            name: &name,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await?;
    Ok(name)
}

/// Rename a Link type; the Links that have it read the new name.
///
/// # Errors
///
/// 404 for a type the company does not have, a form error for a name that
/// does not fit or is taken, or the database's error.
pub async fn rename_type(
    company: Ulid,
    actor: i64,
    id: Ulid,
    name: Option<&str>,
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        take_turns(tx, company).await?;
        let (old, types) = one(tx, id).await?;
        let name = named(name)?;
        if old.name == name {
            return Ok(());
        }
        refuse_taken(&types, &name, Some(id))?;
        db::query!(
            tx,
            "UPDATE link_types SET name = {name}, updated_at = now() WHERE id = {id}"
        )
        .update()
        .await?;
        let event = Event::LinkTypeRenamed {
            link_type: id,
            old: &old.name,
            new: &name,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// Retire a Link type, so it is no longer offered, or bring it back. Links
/// that have it keep it.
///
/// # Errors
///
/// 404 for a type the company does not have, or the database's error.
pub async fn retire_type(
    company: Ulid,
    actor: i64,
    id: Ulid,
    retired: bool,
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        take_turns(tx, company).await?;
        let (link_type, _) = one(tx, id).await?;
        if link_type.retired == retired {
            return Ok(());
        }
        db::query!(
            tx,
            "UPDATE link_types SET retired_at = CASE WHEN {retired} THEN now() END, updated_at = now()
             WHERE id = {id}"
        )
        .update()
        .await?;
        let event = Event::LinkTypeRetired {
            link_type: id,
            name: &link_type.name,
            retired,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}
