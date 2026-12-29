//! Which Facts a Document type usually holds (W14.13, F14.16, D-224): a lease
//! says a monthly rent, an owner and a tenant. An admin lists them on the
//! Document types page, and the Document's page offers those nobody recorded
//! from it yet, so that everyone gives the same thing the same name.
//!
//! It is a help and never a rule: anything else can be recorded, nothing has
//! to be, and a Fact keeps its name and value when the list changes. One
//! thing it does decide: of what may be true several at once, such as a
//! tenant, a second one is recorded beside the first without a question.

use std::collections::BTreeMap;

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::validation::InvalidInput;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use crate::access::Gate;
use crate::activity::{self, Event};
use crate::document_types;
use crate::facts::Kind;
use crate::forms::{blank, line};
use crate::tenancy;

pub const NAME_TAKEN: &str = "This type has a Fact of that name already.";
pub const LIMIT: &str = "A Document type can have at most 40 usual Facts.";

/// A Fact as a type's list has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usual {
    pub name: String,
    pub kind: Kind,
    /// Of a number alone.
    pub unit: Option<String>,
    /// Several may be true at once.
    pub several: bool,
}

/// One on the list of the Document types page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Listed {
    pub id: Ulid,
    #[serde(flatten)]
    pub usual: Usual,
}

#[derive(db::FromRow)]
struct Row {
    id: Ulid,
    type_id: Ulid,
    name: String,
    kind: String,
    unit: Option<String>,
    several: bool,
}

impl Row {
    fn listed(self) -> laravel::Result<(Ulid, Listed)> {
        let kind = Kind::from_name(&self.kind)
            .ok_or_else(|| laravel::Error::msg(format!("no kind of Fact {}", self.kind)))?;
        let usual = Usual {
            name: self.name,
            kind,
            unit: self.unit,
            several: self.several,
        };
        Ok((self.type_id, Listed { id: self.id, usual }))
    }
}

impl Usual {
    /// As an entry of the Activity log keeps it.
    fn logged(&self) -> Json {
        json!({
            "name": self.name,
            "value_kind": self.kind.label(),
            "unit": self.unit,
            "several": self.several,
        })
    }
}

/// One as typed.
#[laravel::input]
#[validate(authenticated)]
pub struct Typed {
    #[serde(default)]
    #[validate(max_length(300))]
    pub name: Option<String>,
    pub kind: Kind,
    #[serde(default)]
    #[validate(max_length(100))]
    pub unit: Option<String>,
    #[serde(default)]
    pub several: bool,
}

impl Typed {
    pub(crate) fn read(&self) -> Result<Usual, InvalidInput> {
        let mut errors = InvalidInput::new();
        let mut wrong = |field: &str, message: &str| {
            errors.add(field.to_owned(), message.to_owned());
        };
        if blank(self.name.as_deref()) {
            wrong("name", "Enter what it is, such as Monthly rent.");
        }
        let name = line("name", self.name.as_deref(), 100, &mut wrong);
        // Of a number alone, whatever was sent.
        let unit = (self.kind == Kind::Number)
            .then(|| line("unit", self.unit.as_deref(), 30, &mut wrong))
            .flatten();
        match name {
            Some(name) if errors.is_empty() => Ok(Usual {
                name,
                kind: self.kind,
                unit,
                several: self.several,
            }),
            _ => Err(errors),
        }
    }
}

/// The list of every type of the company of `tx`, in the order they were
/// added; a type without any is left out.
///
/// # Errors
///
/// Returns the database's error.
pub async fn all(tx: &mut Transaction<'_>) -> laravel::Result<BTreeMap<Ulid, Vec<Listed>>> {
    let rows = db::query!(
        tx,
        "SELECT id, type_id, name, kind, unit, several FROM document_type_facts ORDER BY created_at, id"
    )
    .select_as::<Row>()
    .await?;
    let mut by_type: BTreeMap<Ulid, Vec<Listed>> = BTreeMap::new();
    for row in rows {
        let (document_type, listed) = row.listed()?;
        by_type.entry(document_type).or_default().push(listed);
    }
    Ok(by_type)
}

/// What the type of `document` usually says, in the order of its list. Check
/// that the person can open the Document first.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn of_document(
    tx: &mut Transaction<'_>,
    gate: &Gate,
    document: Ulid,
) -> laravel::Result<Vec<Usual>> {
    let document_type = gate.type_of(tx, document).await?;
    db::query!(
        tx,
        "SELECT id, type_id, name, kind, unit, several FROM document_type_facts
         WHERE type_id = {document_type} ORDER BY created_at, id"
    )
    .select_as::<Row>()
    .await?
    .into_iter()
    .map(|row| Ok(row.listed()?.1.usual))
    .collect()
}

/// Put one at the end of the list of `document_type`.
///
/// # Errors
///
/// 404 for a type the company does not have; a form error for what does not
/// fit, a name the list has already, or one too many; or the database's
/// error.
pub async fn add(
    company: Ulid,
    actor: i64,
    document_type: Ulid,
    typed: &Typed,
) -> laravel::Result<()> {
    let new = typed.read()?;
    tenancy::within(company, async |tx| {
        document_types::one(tx, document_type).await?;
        insert(tx, company, actor, document_type, &new).await
    })
    .await
    .map_err(translate)
}

/// Put `new` at the end of the list, in a transaction of whoever calls this:
/// what [`translate`] makes of the database's refusals is theirs to say.
///
/// # Errors
///
/// Returns the database's error, also for a name the list has already.
pub(crate) async fn insert(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    document_type: Ulid,
    new: &Usual,
) -> laravel::Result<()> {
    let id = str::ulid();
    let Usual {
        name,
        kind,
        unit,
        several,
    } = new;
    let kind = kind.name();
    db::query!(
        tx,
        "INSERT INTO document_type_facts (company_id, id, type_id, name, kind, unit, several)
         VALUES ({company}, {id}, {document_type}, {name}, {kind}, {unit}, {several})"
    )
    .insert()
    .await?;
    let event = Event::TypeFactAdded {
        document_type,
        fact: id,
        new: new.logged(),
    };
    activity::record(tx, company, Some(actor), &event).await
}

/// Change the one with this `id`. Facts recorded before stay as they are.
///
/// # Errors
///
/// As [`add`], and 404 for one that is not on the list of `document_type`.
pub async fn change(
    company: Ulid,
    actor: i64,
    document_type: Ulid,
    id: Ulid,
    typed: &Typed,
) -> laravel::Result<()> {
    let new = typed.read()?;
    tenancy::within(company, async |tx| {
        let old = one(tx, document_type, id).await?;
        if old == new {
            return Ok(());
        }
        let Usual {
            name,
            kind,
            unit,
            several,
        } = &new;
        let kind = kind.name();
        db::query!(
            tx,
            "UPDATE document_type_facts
             SET name = {name}, kind = {kind}, unit = {unit}, several = {several}, updated_at = now()
             WHERE id = {id} AND type_id = {document_type}"
        )
        .update()
        .await?;
        let event = Event::TypeFactChanged {
            document_type,
            fact: id,
            old: old.logged(),
            new: new.logged(),
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
    .map_err(translate)
}

/// Take the one with this `id` off the list. Facts recorded before stay.
///
/// # Errors
///
/// 404 for one that is not on the list of `document_type`, or the database's
/// error.
pub async fn remove(
    company: Ulid,
    actor: i64,
    document_type: Ulid,
    id: Ulid,
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        let old = one(tx, document_type, id).await?;
        db::query!(
            tx,
            "DELETE FROM document_type_facts WHERE id = {id} AND type_id = {document_type}"
        )
        .delete()
        .await?;
        let event = Event::TypeFactRemoved {
            document_type,
            fact: id,
            name: &old.name,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// The one with this `id`, its type held for the change; 404 when the company
/// has no such type, or the type no such Fact.
async fn one(tx: &mut Transaction<'_>, document_type: Ulid, id: Ulid) -> laravel::Result<Usual> {
    document_types::one(tx, document_type).await?;
    let row = db::query!(
        tx,
        "SELECT id, type_id, name, kind, unit, several FROM document_type_facts
         WHERE id = {id} AND type_id = {document_type}"
    )
    .select_one_as::<Row>()
    .await?;
    match row {
        Some(row) => Ok(row.listed()?.1.usual),
        None => laravel::abort!(404),
    }
}

/// The database's refusals that a person can act on, as form errors.
pub(crate) fn translate(error: laravel::Error) -> laravel::Error {
    let text = format!("{error:#}");
    let message = if text.contains("document_type_facts_one_name") {
        NAME_TAKEN
    } else if text.contains("at most 40 usual Facts") {
        LIMIT
    } else {
        return error;
    };
    let mut errors = InvalidInput::new();
    errors.add("name", message);
    errors.into()
}
