//! Details and their history (W2.5, D-156, D-071, D-043): a Document's
//! title, its standard details (document date, reference number, amount with
//! its currency, expiry date, event date) and its type's fields.
//!
//! - Details belong to the Document, not to a Version, so Contribute on its
//!   Folder changes them, also when it has an Official Version; View only
//!   reads them ([`of`]).
//! - The history is the Activity log: every save that changes something
//!   ([`change`]) is one entry with the old and new values of what changed,
//!   read by Contribute and above (`activity::entries`).
//! - Changing the type keeps only the values sent for the new type's fields;
//!   the old ones stay in the entry.
//! - The database holds the same rules (database/sql/0028_document_details.sql)
//!   and counts each Document's changes, so a save made from an older page is
//!   refused instead of overwriting someone else's.

use std::collections::BTreeMap;

use laravel::db::{self, Transaction};
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::time::civil::Date;
use laravel::validation::{InvalidInput, Sometimes, invalid};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::access::{self, Level};
use crate::activity::{self, Event};
use crate::approvals;
use crate::document_types::{self, CURRENCIES, DocumentType, Field};
use crate::sensitivity::Sensitivity;

/// What a save from an older page is told.
pub const STALE: &str = "Someone changed these details meanwhile. Reload the page and try again.";

/// What a place or a keeper is told without a paper original to go with it.
pub const PAPER_NOT_KEPT: &str =
    "Say that the paper original is kept to record where it is or who keeps it.";

/// The years a date may be in: far enough for any record, and close enough
/// to catch a year typed as 0206 (D-156).
pub(crate) const YEARS: std::ops::RangeInclusive<i16> = 1900..=2100;

/// An exact amount of money, never floating point.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Amount {
    /// With two decimals, no separators: "1234.50".
    pub amount: String,
    pub currency: String,
}

/// Whether the company keeps the paper a Document was scanned from (D-026,
/// D-157).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum PaperOriginal {
    Kept,
    /// The company does not have one.
    None,
}

/// What is known of a Document's paper original. Nobody has said, when
/// `original` is none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Paper {
    pub original: Option<PaperOriginal>,
    /// Where it is, for one that is kept.
    pub location: Option<String>,
    /// Who keeps it: any name, as they may have no account.
    pub keeper: Option<String>,
}

/// The details every Document can have, whatever its type (D-071).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Standard {
    pub reference: Option<String>,
    pub document_date: Option<Date>,
    pub amount: Option<Amount>,
    pub expiry_date: Option<Date>,
    pub event_date: Option<Date>,
    /// The day someone should look at it again (W10.2, D-229).
    pub review_date: Option<Date>,
    /// The paper original and the sensitivity label (W2.6, D-157).
    pub paper: Paper,
    pub sensitivity: Option<Sensitivity>,
}

/// The standard details as a form sent them: `None` for one it left out,
/// `Some(None)` for one it sent blank.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sent<'a> {
    pub reference: Option<Option<&'a str>>,
    pub document_date: Option<Option<&'a str>>,
    pub amount: Option<Option<&'a str>>,
    /// The amount's currency; read only with an amount.
    pub currency: Option<&'a str>,
    pub expiry_date: Option<Option<&'a str>>,
    pub event_date: Option<Option<&'a str>>,
    pub review_date: Option<Option<&'a str>>,
    pub paper_original: Option<Option<PaperOriginal>>,
    pub paper_location: Option<Option<&'a str>>,
    pub paper_keeper: Option<Option<&'a str>>,
    pub sensitivity: Option<Option<Sensitivity>>,
}

impl Standard {
    /// These details with what the form sent: a detail it left out stays as
    /// it is, one sent blank is cleared. A message for each that does not fit
    /// goes to `errors` under its own name. How long a text may be is the
    /// form's rule.
    #[must_use]
    pub fn with(&self, sent: Sent<'_>, errors: &mut InvalidInput) -> Self {
        Self {
            reference: match sent.reference {
                None => self.reference.clone(),
                Some(text) => filled(text).map(str::to_owned),
            },
            document_date: date(
                "document_date",
                "document date",
                self.document_date,
                sent.document_date,
                errors,
            ),
            amount: match sent.amount {
                None => self.amount.clone(),
                Some(text) => filled(text).and_then(|text| {
                    // An amount keeps its currency unless another is chosen.
                    let currency = filled(sent.currency)
                        .or(self.amount.as_ref().map(|before| before.currency.as_str()))
                        .unwrap_or("PHP");
                    amount(text, currency)
                        .map_err(|(key, message)| {
                            errors.add(key, message);
                        })
                        .ok()
                }),
            },
            expiry_date: date(
                "expiry_date",
                "expiry date",
                self.expiry_date,
                sent.expiry_date,
                errors,
            ),
            event_date: date(
                "event_date",
                "event date",
                self.event_date,
                sent.event_date,
                errors,
            ),
            review_date: date(
                "review_date",
                "review date",
                self.review_date,
                sent.review_date,
                errors,
            ),
            paper: self.paper.with(sent, errors),
            sensitivity: sent.sensitivity.unwrap_or(self.sensitivity),
        }
    }
}

impl Paper {
    fn with(&self, sent: Sent<'_>, errors: &mut InvalidInput) -> Self {
        let original = sent.paper_original.unwrap_or(self.original);
        let (location, keeper) = (
            sent.paper_location.and_then(filled),
            sent.paper_keeper.and_then(filled),
        );
        if original != Some(PaperOriginal::Kept) {
            // Only a paper that is kept is somewhere, or with someone. Where
            // it was goes with the answer; anything typed now is not dropped
            // without a word.
            if location.or(keeper).is_some() {
                errors.add("paper_original", PAPER_NOT_KEPT);
            }
            return Self {
                original,
                ..Self::default()
            };
        }
        let text = |sent: Option<_>, typed: Option<&str>, before: &Option<String>| match sent {
            None => before.clone(),
            Some(_) => typed.map(str::to_owned),
        };
        Self {
            original,
            location: text(sent.paper_location, location, &self.location),
            keeper: text(sent.paper_keeper, keeper, &self.keeper),
        }
    }
}

/// Today's date in Manila (D-063).
///
/// # Errors
///
/// Returns an error when the time zone is not known.
pub fn today() -> laravel::Result<Date> {
    Ok(laravel::now().in_tz("Asia/Manila")?.date())
}

fn filled(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|text| !text.is_empty())
}

fn date(
    key: &'static str,
    name: &str,
    before: Option<Date>,
    sent: Option<Option<&str>>,
    errors: &mut InvalidInput,
) -> Option<Date> {
    let Some(sent) = sent else { return before };
    let text = filled(sent)?;
    let date = text
        .parse::<Date>()
        .ok()
        .filter(|date| date.to_string() == text)
        // One kept from before the rule may stay.
        .filter(|date| YEARS.contains(&date.year()) || Some(*date) == before);
    if date.is_none() {
        errors.add(
            key,
            format!("Enter the {name} as YYYY-MM-DD, from 1900 to 2100."),
        );
    }
    date
}

pub(crate) fn amount(text: &str, currency: &str) -> Result<Amount, (&'static str, &'static str)> {
    let number = document_types::decimal(text, 2)
        .ok_or(("amount", "Enter the amount as a number, such as 1,234.50."))?;
    if !CURRENCIES.contains(&currency) {
        return Err(("currency", "Choose the currency from the list."));
    }
    // One way to write each amount, so 1234.5 is no change from 1,234.50.
    let (sign, digits) = number
        .strip_prefix('-')
        .map_or(("", number.as_str()), |digits| ("-", digits));
    let (whole, cents) = digits.split_once('.').unwrap_or((digits, ""));
    let whole = whole.trim_start_matches('0');
    let whole = if whole.is_empty() { "0" } else { whole };
    let sign = if whole == "0" && cents.trim_matches('0').is_empty() {
        ""
    } else {
        sign
    };
    Ok(Amount {
        amount: format!("{sign}{whole}.{cents:0<2}"),
        currency: currency.to_owned(),
    })
}

/// The form that changes a filed Document's details: a detail it leaves out
/// stays, one it sends blank is cleared.
#[laravel::input]
#[validate(authenticated)]
pub struct Changes {
    /// The revision the page was drawn from ([`Details::revision`]).
    #[validate(required)]
    revision: i32,
    #[validate(required, max_length(255))]
    title: String,
    #[validate(required, max_length(26))]
    document_type: String,
    #[validate(max_length(255))]
    reference: Sometimes<Option<String>>,
    #[validate(max_length(30))]
    document_date: Sometimes<Option<String>>,
    #[validate(max_length(30))]
    amount: Sometimes<Option<String>>,
    #[serde(default)]
    #[validate(max_length(3))]
    currency: Option<String>,
    #[validate(max_length(30))]
    expiry_date: Sometimes<Option<String>>,
    #[validate(max_length(30))]
    event_date: Sometimes<Option<String>>,
    #[validate(max_length(30))]
    review_date: Sometimes<Option<String>>,
    paper_original: Sometimes<Option<PaperOriginal>>,
    #[validate(max_length(255))]
    paper_location: Sometimes<Option<String>>,
    #[validate(max_length(255))]
    paper_keeper: Sometimes<Option<String>>,
    sensitivity: Sometimes<Option<Sensitivity>>,
    /// The values of the type's fields, by field id, as typed (D-153).
    #[serde(default)]
    #[validate(each(max_length(1000)))]
    details: BTreeMap<String, Option<String>>,
    /// An amount field's currency, by field id.
    #[serde(default)]
    #[validate(each(max_length(3)))]
    currencies: BTreeMap<String, Option<String>>,
}

impl Changes {
    fn standard(&self) -> Sent<'_> {
        fn sent(field: &Sometimes<Option<String>>) -> Option<Option<&str>> {
            field.present().map(Option::as_deref)
        }
        Sent {
            reference: sent(&self.reference),
            document_date: sent(&self.document_date),
            amount: sent(&self.amount),
            currency: self.currency.as_deref(),
            expiry_date: sent(&self.expiry_date),
            event_date: sent(&self.event_date),
            review_date: sent(&self.review_date),
            paper_original: self.paper_original.present().copied(),
            paper_location: sent(&self.paper_location),
            paper_keeper: sent(&self.paper_keeper),
            sensitivity: self.sensitivity.present().copied(),
        }
    }
}

/// What one save changed, as its Activity log entry keeps it: the old and
/// new values of only what changed, under the names `document.filed` uses,
/// and the label each type field had at the time.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Change {
    pub old: Map<String, Value>,
    pub new: Map<String, Value>,
    /// The labels of the type fields among them, by field id.
    pub labels: BTreeMap<String, String>,
}

impl Change {
    fn note(&mut self, name: &str, old: Value, new: Value) {
        if old != new {
            self.old.insert(name.to_owned(), old);
            self.new.insert(name.to_owned(), new);
        }
    }

    fn between(before: &Held, after: &Held) -> Self {
        let mut change = Self::default();
        change.note("title", json!(before.title), json!(after.title));
        let (old, new) = (&before.standard, &after.standard);
        change.note("reference", json!(old.reference), json!(new.reference));
        change.note(
            "document_date",
            json!(old.document_date),
            json!(new.document_date),
        );
        change.note("amount", json!(old.amount), json!(new.amount));
        change.note(
            "expiry_date",
            json!(old.expiry_date),
            json!(new.expiry_date),
        );
        change.note("event_date", json!(old.event_date), json!(new.event_date));
        change.note(
            "review_date",
            json!(old.review_date),
            json!(new.review_date),
        );
        change.note(
            "paper_original",
            json!(old.paper.original),
            json!(new.paper.original),
        );
        change.note(
            "paper_location",
            json!(old.paper.location),
            json!(new.paper.location),
        );
        change.note(
            "paper_keeper",
            json!(old.paper.keeper),
            json!(new.paper.keeper),
        );
        change.note(
            "sensitivity",
            json!(old.sensitivity),
            json!(new.sensitivity),
        );
        let (from, to) = (&before.document_type, &after.document_type);
        if from.id != to.id {
            change.note("type_id", json!(from.id), json!(to.id));
            change.note("type", json!(from.name), json!(to.name));
        }

        let (mut old, mut new) = (Map::new(), Map::new());
        for field in from.fields.iter().chain(&to.fields) {
            let key = field.id.to_string();
            let values = (before.values.get(&key), after.values.get(&key));
            if values.0 != values.1 {
                old.insert(key.clone(), json!(values.0));
                new.insert(key.clone(), json!(values.1));
                change.labels.insert(key, field.label.clone());
            }
        }
        change.note("details", Value::Object(old), Value::Object(new));
        change
    }

    fn is_empty(&self) -> bool {
        self.new.is_empty()
    }
}

/// A Document's details as code works with them.
struct Held {
    title: String,
    document_type: DocumentType,
    standard: Standard,
    values: Map<String, Value>,
}

/// One of the Document's type fields with its value.
#[derive(Clone, Debug, Serialize)]
pub struct FieldValue {
    #[serde(flatten)]
    pub field: Field,
    /// As the Document keeps it (D-153); none when it was left blank.
    pub value: Option<Value>,
}

/// A filed Document's details, for someone who may open it, as the Document
/// page draws them.
#[derive(Clone, Debug, Serialize)]
pub struct Details {
    pub document: Ulid,
    /// Sent back with a change, so an older page's save is refused.
    pub revision: i32,
    /// Whether the person may change them (Contribute).
    pub can_edit: bool,
    pub title: String,
    pub type_id: Ulid,
    pub type_name: String,
    pub standard: Standard,
    /// Whether its expiry date has passed (D-038, D-157): from the day after
    /// it, in Manila. Worked out when read, and apart from the Version state.
    pub expired: bool,
    /// The type's fields in order: those still asked for, and a retired one
    /// only where the Document has a value for it.
    pub fields: Vec<FieldValue>,
}

/// The details of `document`, if `user` may open it (View on its Folder).
///
/// # Errors
///
/// Returns 404 when they may not, or the database's error.
pub async fn of(company: Ulid, user: i64, document: Ulid) -> laravel::Result<Details> {
    access::within(company, user, async |tx, gate| {
        let folder = gate.document(tx, document, Level::View).await?;
        let level = gate.folder(tx, folder, Level::View).await?;
        read(tx, document, level).await
    })
    .await
}

/// The same inside a transaction that has checked already, for someone
/// holding `level` on the Document's Folder.
///
/// # Errors
///
/// Returns 404 when there is no such Document, or the database's error.
pub(crate) async fn read(
    tx: &mut Transaction<'_>,
    document: Ulid,
    level: Level,
) -> laravel::Result<Details> {
    let (held, revision) = held(tx, document).await?;
    let Held {
        title,
        document_type,
        standard,
        values,
    } = held;
    let today = today()?;
    Ok(Details {
        document,
        revision,
        can_edit: level >= Level::Contribute,
        title,
        type_id: document_type.id,
        type_name: document_type.name,
        expired: standard.expiry_date.is_some_and(|expiry| expiry < today),
        standard,
        fields: document_type
            .fields
            .into_iter()
            .map(|field| FieldValue {
                value: values.get(&field.id.to_string()).cloned(),
                field,
            })
            .filter(|field| !field.field.retired || field.value.is_some())
            .collect(),
    })
}

/// The details `document` has now, with its type whole, and their revision.
async fn held(tx: &mut Transaction<'_>, document: Ulid) -> laravel::Result<(Held, i32)> {
    let Some(row) = access::details(tx, document).await? else {
        laravel::abort!(404)
    };
    let Some(document_type) = document_types::named(tx, row.document_type_id).await? else {
        laravel::abort!(404)
    };
    let held = Held {
        title: row.title,
        document_type,
        standard: Standard {
            reference: row.reference,
            document_date: row.document_date,
            amount: row
                .amount
                .zip(row.currency)
                .map(|(amount, currency)| Amount { amount, currency }),
            expiry_date: row.expiry_date,
            event_date: row.event_date,
            review_date: row.review_date,
            paper: Paper {
                original: row.paper_original,
                location: row.paper_location,
                keeper: row.paper_keeper,
            },
            sensitivity: row.sensitivity,
        },
        values: row.type_details,
    };
    Ok((held, row.details_revision))
}

/// Change the details of `document` as `form` says, done by `actor`, who
/// needs Contribute on its Folder. One Activity log entry holds what
/// changed; a save that changes nothing writes nothing.
///
/// # Errors
///
/// Returns 404 or 403 from the Folder check, a form error for a value that
/// does not fit, a type that is not offered or a page that is out of date,
/// or the database's error.
pub async fn change(
    company: Ulid,
    actor: i64,
    document: Ulid,
    form: &Changes,
) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        // This holds the Document, so of two saves at once the second meets
        // the first's revision.
        gate.document(tx, document, Level::Contribute).await?;
        let chosen = form.document_type.parse::<Ulid>().ok();
        if let Some(chosen) = chosen {
            document_types::keep(tx, chosen).await?;
        }
        let (before, revision) = held(tx, document).await?;
        if form.revision != revision {
            invalid!(revision => STALE);
        }

        let mut errors = InvalidInput::new();
        let standard = before.standard.with(form.standard(), &mut errors);
        let same_type = chosen == Some(before.document_type.id);
        // The type it has may stay though retired; a new one must be offered.
        let document_type = if same_type {
            before.document_type.clone()
        } else {
            let offered = document_types::offered(tx).await?;
            match chosen.and_then(|id| document_types::find(&offered, id)) {
                Some(document_type) => document_type.clone(),
                None => invalid!(document_type => document_types::NOT_OFFERED),
            }
        };
        let none = Map::new();
        let values = document_types::revised(
            &document_type,
            if same_type { &before.values } else { &none },
            &form.details,
            &form.currencies,
            &mut errors,
        );
        if !errors.is_empty() {
            return Err(errors.into());
        }

        let after = Held {
            title: form.title.trim().to_owned(),
            document_type,
            standard,
            values,
        };
        let change = Change::between(&before, &after);
        if change.is_empty() {
            return Ok(());
        }
        // Another type has other steps, or none (W10.1, D-233).
        if !same_type {
            approvals::stop_all(tx, company, actor, document).await?;
        }
        save(tx, document, &after).await?;
        let event = Event::DetailsChanged {
            document,
            change: &change,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

async fn save(tx: &mut Transaction<'_>, document: Ulid, held: &Held) -> laravel::Result<()> {
    let standard = &held.standard;
    let (amount, currency) = standard
        .amount
        .as_ref()
        .map(|a| (a.amount.as_str(), a.currency.as_str()))
        .unzip();
    let values = json!(held.values);
    let paper = &standard.paper;
    db::query!(
        tx,
        "UPDATE documents
         SET title = {held.title}, document_type_id = {held.document_type.id},
             type_details = {values}::jsonb, reference = {standard.reference},
             document_date = {standard.document_date}, amount = {amount}::text::numeric,
             currency = {currency}, expiry_date = {standard.expiry_date},
             event_date = {standard.event_date}, review_date = {standard.review_date}, paper_original = {paper.original},
             paper_location = {paper.location}, paper_keeper = {paper.keeper},
             sensitivity = {standard.sensitivity}, updated_at = now()
         WHERE id = {document}"
    )
    .update()
    .await?;
    Ok(())
}
