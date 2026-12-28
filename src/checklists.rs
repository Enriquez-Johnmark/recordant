//! Checklists (W10.3, D-231): the Document types a Contact or a Project
//! should have. Company admins keep the lists; whoever may change a Contact
//! or a Project gives it one.
//!
//! What is missing is worked out for the reader alone, by
//! [`Gate::linked_types`]: a type is there when a Document of it is linked,
//! they can open it, and it has an Official Version and has not expired. The
//! page says that only Documents they can open count, to everyone alike, so
//! it never tells of another (D-056).

use std::collections::BTreeSet;

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::validation::{InvalidInput, invalid};
use serde::Serialize;

use crate::abilities::Abilities;
use crate::access::LinkedType;
use crate::activity::{self, Event};
use crate::links::To;
use crate::{contacts, document_types, forms, merges, requests, tenancy};

/// The most lists a company has, and types a list has.
pub const MOST: i64 = 100;
pub const MOST_TYPES: usize = 50;

const NAME: &str = "Enter a name.";
pub const NAME_TAKEN: &str = "Another checklist has this name.";
const TOO_MANY: &str = "A company has at most 100 checklists. Delete one first.";
const NO_TYPES: &str = "Choose at least one Document type.";
const CHOOSE: &str = "Choose one from the list.";

/// A checklist as its form sends it.
#[laravel::input]
#[validate(authenticated)]
pub struct Sent {
    #[serde(default)]
    #[validate(max_length(1000))]
    name: Option<String>,
    /// Asked for only when it is new: one never changes from Contacts to
    /// Projects.
    #[serde(default)]
    is_for: Option<To>,
    #[serde(default)]
    #[validate(max_items(50), each(max_length(26)))]
    types: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ListedType {
    pub id: Ulid,
    pub name: String,
    pub retired: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Checklist {
    pub id: Ulid,
    pub name: String,
    /// `contact` or `project`.
    pub is_for: String,
    pub types: Vec<ListedType>,
}

#[derive(db::FromRow)]
struct Row {
    id: Ulid,
    name: String,
    is_for: String,
    type_id: Option<Ulid>,
    type_name: Option<String>,
    retired: bool,
}

/// Every checklist of the company, by what it is for and then by name.
///
/// # Errors
///
/// Returns the database's error.
pub async fn all(tx: &mut Transaction<'_>) -> laravel::Result<Vec<Checklist>> {
    let rows = db::query!(
        tx,
        "SELECT c.id, c.name, c.is_for, t.id AS type_id, t.name AS type_name, t.retired_at IS NOT NULL AS retired
         FROM checklists c
         LEFT JOIN checklist_types o ON o.company_id = c.company_id AND o.checklist_id = c.id
         LEFT JOIN document_types t ON t.company_id = o.company_id AND t.id = o.document_type_id
         ORDER BY c.is_for, lower(c.name), c.id, lower(t.name), t.id"
    )
    .select_as::<Row>()
    .await?;
    let mut lists: Vec<Checklist> = Vec::new();
    for row in rows {
        if lists.last().is_none_or(|last| last.id != row.id) {
            lists.push(Checklist {
                id: row.id,
                name: row.name,
                is_for: row.is_for,
                types: Vec::new(),
            });
        }
        if let (Some(list), Some(id), Some(name)) = (lists.last_mut(), row.type_id, row.type_name) {
            list.types.push(ListedType {
                id,
                name,
                retired: row.retired,
            });
        }
    }
    Ok(lists)
}

/// How a type on the list stands, for the reader alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    There,
    Expired,
    Missing,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Required {
    #[serde(flatten)]
    pub document_type: ListedType,
    pub standing: Standing,
}

/// The checklist of a Contact or a Project, for its page.
#[derive(Debug, Serialize)]
pub struct OnRecord {
    /// None when it has none.
    pub chosen: Option<Ulid>,
    pub name: Option<String>,
    pub types: Vec<Required>,
    /// The ones it can have; empty for someone who may not change it.
    pub offered: Vec<Offered>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Offered {
    pub id: Ulid,
    pub name: String,
}

impl OnRecord {
    /// The types to ask about ([`Self::stands`]).
    pub(crate) fn asks(&self) -> Vec<Ulid> {
        self.types.iter().map(|one| one.document_type.id).collect()
    }

    /// Say how each type stands, from what the reader can open of it.
    pub(crate) fn stands(&mut self, linked: &[LinkedType]) {
        for one in &mut self.types {
            let found = linked.iter().find(|it| it.id == one.document_type.id);
            one.standing = match found.and_then(|it| it.standing) {
                Some(true) => Standing::There,
                Some(false) => Standing::Expired,
                None => Standing::Missing,
            };
        }
    }
}

/// The checklist of `record`, with every type missing until
/// [`OnRecord::stands`] is told what is there.
///
/// # Errors
///
/// Returns the database's error.
pub async fn on_record(
    tx: &mut Transaction<'_>,
    (to, record): (To, Ulid),
    can_change: bool,
) -> laravel::Result<OnRecord> {
    let mut lists = all(tx).await?;
    lists.retain(|list| list.is_for == to.name());
    let (contact, project) = to.either(merges::one_subject(tx, (to, record)).await?);
    // That of the one kept goes before that of a duplicate merged into it.
    let chosen: Option<Ulid> = db::query!(
        tx,
        "SELECT checklist_id FROM record_checklists
         WHERE contact_id = ANY (string_to_array({contact}, ','))
            OR project_id = ANY (string_to_array({project}, ','))
         ORDER BY coalesce(contact_id, project_id) <> {record}, coalesce(contact_id, project_id)
         LIMIT 1"
    )
    .scalar()
    .await?;
    let list = lists.iter().find(|list| Some(list.id) == chosen);
    let types = list
        .map(|list| &list.types[..])
        .unwrap_or_default()
        .iter()
        .map(|document_type| Required {
            document_type: document_type.clone(),
            standing: Standing::Missing,
        })
        .collect();
    Ok(OnRecord {
        chosen,
        name: list.map(|list| list.name.clone()),
        types,
        offered: if can_change {
            lists
                .into_iter()
                .map(|list| Offered {
                    id: list.id,
                    name: list.name,
                })
                .collect()
        } else {
            Vec::new()
        },
    })
}

/// Give `record` the checklist `chosen`, or none.
///
/// # Errors
///
/// 404 for a Contact or Project that is not there, 403 for someone who may
/// not change it, a form error for a list that is not for it, or the
/// database's error.
pub async fn give(
    company: Ulid,
    actor: (i64, Abilities),
    (to, record): (To, Ulid),
    chosen: Option<&str>,
) -> laravel::Result<()> {
    contacts::changing(company, actor, requests::refusal(to), async |tx| {
        requests::hold(tx, (to, record)).await?;
        // One that is being deleted is gone by the time it is looked up.
        if let Some(id) = forms::filled(chosen) {
            db::query!(
                tx,
                "SELECT id FROM checklists WHERE id = {id} FOR KEY SHARE"
            )
            .select()
            .await?;
        }
        let lists = all(tx).await?;
        let new = match forms::filled(chosen) {
            None => None,
            Some(id) => {
                let found = lists
                    .iter()
                    .find(|list| list.is_for == to.name() && list.id.to_string() == id);
                if found.is_none() {
                    invalid!(checklist => CHOOSE);
                }
                found
            }
        };
        let (contact, project) = to.either(record);
        let old: Option<Ulid> = db::query!(
            tx,
            "SELECT checklist_id FROM record_checklists WHERE contact_id = {contact} OR project_id = {project}"
        )
        .scalar()
        .await?;
        if old == new.map(|list| list.id) {
            return Ok(());
        }
        db::query!(
            tx,
            "DELETE FROM record_checklists WHERE contact_id = {contact} OR project_id = {project}"
        )
        .delete()
        .await?;
        if let Some(list) = new {
            let id = list.id;
            db::query!(
                tx,
                "INSERT INTO record_checklists (company_id, checklist_id, contact_id, project_id)
                 VALUES ({company}, {id}, {contact}, {project})"
            )
            .insert()
            .await?;
        }
        let event = Event::ChecklistGiven {
            to,
            record,
            old: lists
                .iter()
                .find(|list| Some(list.id) == old)
                .map(|list| list.name.as_str()),
            new: new.map(|list| list.name.as_str()),
        };
        activity::record(tx, company, Some(actor.0), &event).await
    })
    .await
}

/// One change to the company's lists at a time, so that a name is free when
/// it is taken and the limit holds.
async fn take_turns(tx: &mut Transaction<'_>, company: Ulid) -> laravel::Result<()> {
    db::query!(
        tx,
        "SELECT pg_advisory_xact_lock(hashtextextended('checklists ' || {company}, 0))"
    )
    .select()
    .await?;
    Ok(())
}

/// What a form sent, when it fits: the name, and the types in it.
async fn fitting(
    tx: &mut Transaction<'_>,
    sent: &Sent,
    is_for: &str,
    except: Option<&Checklist>,
) -> laravel::Result<(String, Vec<Ulid>)> {
    let mut errors = InvalidInput::new();
    let mut wrong = |field: &str, message: &str| {
        errors.add(field.to_owned(), message.to_owned());
    };
    let name = forms::line("name", sent.name.as_deref(), 100, &mut wrong);
    if forms::blank(sent.name.as_deref()) {
        wrong("name", NAME);
    }
    let offered = document_types::offered(tx).await?;
    let mut types = BTreeSet::new();
    for id in &sent.types {
        let id = id.parse::<Ulid>().ok().filter(|id| {
            // A retired one stays on a list that has it.
            document_types::find(&offered, *id).is_some()
                || except.is_some_and(|list| list.types.iter().any(|one| one.id == *id))
        });
        match id {
            Some(id) => drop(types.insert(id)),
            None => wrong("types", document_types::NOT_OFFERED),
        }
    }
    if sent.types.is_empty() {
        wrong("types", NO_TYPES);
    }
    if let Some(name) = &name {
        let lists = all(tx).await?;
        let taken = |list: &&Checklist| {
            list.is_for == is_for
                && list.name.to_lowercase() == name.to_lowercase()
                && except.is_none_or(|own| own.id != list.id)
        };
        if lists.iter().any(|list| taken(&list)) {
            wrong("name", NAME_TAKEN);
        }
        if except.is_none() && i64::try_from(lists.len())? >= MOST {
            wrong("name", TOO_MANY);
        }
    }
    match name {
        Some(name) if errors.is_empty() => Ok((name, types.into_iter().collect())),
        _ => Err(errors.into()),
    }
}

async fn keep_types(
    tx: &mut Transaction<'_>,
    company: Ulid,
    list: Ulid,
    types: &[Ulid],
) -> laravel::Result<()> {
    let types = activity::listed(types);
    db::query!(
        tx,
        "DELETE FROM checklist_types WHERE checklist_id = {list}
           AND document_type_id <> ALL (string_to_array({types}, ','))"
    )
    .delete()
    .await?;
    db::query!(
        tx,
        "INSERT INTO checklist_types (company_id, checklist_id, document_type_id)
         SELECT {company}, {list}, id FROM unnest(string_to_array({types}, ',')) id
         ON CONFLICT DO NOTHING"
    )
    .insert()
    .await?;
    Ok(())
}

/// Add a checklist. For company admins; the handler checks that.
///
/// # Errors
///
/// A form error for what does not fit, or the database's error.
pub async fn add(company: Ulid, actor: i64, sent: &Sent) -> laravel::Result<()> {
    let Some(to) = sent.is_for else {
        invalid!(is_for => "Choose what it is for.");
    };
    let is_for = to.name();
    tenancy::within(company, async |tx| {
        take_turns(tx, company).await?;
        let (name, types) = fitting(tx, sent, is_for, None).await?;
        let id = str::ulid();
        db::query!(
            tx,
            "INSERT INTO checklists (company_id, id, name, is_for, created_by)
             VALUES ({company}, {id}, {name}, {is_for}, {actor})"
        )
        .insert()
        .await?;
        keep_types(tx, company, id, &types).await?;
        let now = one(tx, id).await?;
        record(tx, company, actor, None, Some(&now)).await
    })
    .await
}

/// The checklist `id`, or a 404.
async fn one(tx: &mut Transaction<'_>, id: Ulid) -> laravel::Result<Checklist> {
    let Some(list) = all(tx).await?.into_iter().find(|list| list.id == id) else {
        laravel::abort!(404)
    };
    Ok(list)
}

async fn record(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    old: Option<&Checklist>,
    new: Option<&Checklist>,
) -> laravel::Result<()> {
    let event = Event::ChecklistChanged { old, new };
    activity::record(tx, company, Some(actor), &event).await
}

/// Change the name and types of a checklist, for all that have it.
///
/// # Errors
///
/// 404 for one the company does not have, a form error for what does not
/// fit, or the database's error.
pub async fn change(company: Ulid, actor: i64, id: Ulid, sent: &Sent) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        take_turns(tx, company).await?;
        let old = one(tx, id).await?;
        let (name, types) = fitting(tx, sent, &old.is_for, Some(&old)).await?;
        db::query!(tx, "UPDATE checklists SET name = {name} WHERE id = {id}")
            .update()
            .await?;
        keep_types(tx, company, id, &types).await?;
        let new = one(tx, id).await?;
        if new == old {
            return Ok(());
        }
        record(tx, company, actor, Some(&old), Some(&new)).await
    })
    .await
}

/// Delete a checklist. The Contacts and Projects that had it have none.
///
/// # Errors
///
/// 404 for one the company does not have, or the database's error.
pub async fn delete(company: Ulid, actor: i64, id: Ulid) -> laravel::Result<String> {
    tenancy::within(company, async |tx| {
        take_turns(tx, company).await?;
        let old = one(tx, id).await?;
        db::query!(tx, "DELETE FROM checklists WHERE id = {id}")
            .delete()
            .await?;
        record(tx, company, actor, Some(&old), None).await?;
        Ok(old.name)
    })
    .await
}
