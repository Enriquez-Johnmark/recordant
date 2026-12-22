//! A Folder's list of Documents (W2.5, D-156, D-071): filtered by type, by
//! a range of each standard date or of amounts in one currency, by reference
//! and by the exact value of one of the chosen type's fields, or a range of
//! it (W9.7, D-183), by its sensitivity label, its paper original and whether it has expired (W2.6,
//! D-157), and sorted by a standard detail. Each row says where the
//! Document stands: whether it has an Official Version and, for Contribute
//! and above only, whether a newer Draft waits (W2.13, D-158).
//!
//! The Folders page keeps the filters, order and page in its address, which
//! [`Asked`] reads; saved filters (W2.12, `src/saved_filters.rs`) keep one
//! too.
//!
//! It holds the Documents directly in the Folder, as the Folder's count does
//! (D-154), for someone who can View it. The query itself is
//! `access::Gate::documents`, which joins the Folder check.

use std::fmt;

use laravel::db::{self, Transaction};
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::access::Gate;
use crate::details::{PaperOriginal, YEARS};
use crate::document_types::{self, CURRENCIES, DocumentType, Field, Kind};
use crate::sensitivity::Sensitivity;

/// How many Documents a page of the list holds.
pub const PER_PAGE: i64 = 50;

/// A range of dates, either end open, both ends included.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dates {
    pub from: Option<Date>,
    pub to: Option<Date>,
}

/// A range of amounts in one currency, either end open, both ends included.
/// Amounts are never converted, so a range always names its currency.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Amounts {
    pub currency: String,
    pub from: Option<Decimal>,
    pub to: Option<Decimal>,
}

/// One of the chosen type's fields with exactly this value, as typed. Text
/// matches whatever its capitals, and 1,234.50 finds 1234.5.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldIs {
    pub field: Ulid,
    pub value: String,
    /// An amount's currency; PHP unless chosen.
    pub currency: Option<String>,
}

/// One of the chosen type's number, amount or date fields from one value to
/// another, as typed: either end open, both ends included (W9.7, D-183).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldWithin {
    pub field: Ulid,
    pub from: Option<String>,
    pub to: Option<String>,
    /// The currency of amounts, which are never converted; PHP unless chosen.
    pub currency: Option<String>,
}

/// Documents with this answer, or those nobody has given one for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recorded<T> {
    Is(T),
    Nothing,
}

impl<T> Recorded<T> {
    /// The answer to compare with; none when nothing is recorded.
    pub(crate) fn answer(self) -> Option<T> {
        match self {
            Self::Is(answer) => Some(answer),
            Self::Nothing => None,
        }
    }
}

/// Which Documents of the Folder to list; every one by default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub document_type: Option<Ulid>,
    pub document_date: Dates,
    pub expiry_date: Dates,
    pub event_date: Dates,
    pub amount: Option<Amounts>,
    /// Text the reference contains, whatever its capitals.
    pub reference: Option<String>,
    pub sensitivity: Option<Recorded<Sensitivity>>,
    pub paper_original: Option<Recorded<PaperOriginal>>,
    /// Whether the expiry date has passed, in Manila; a Document without one
    /// has not expired.
    pub expired: Option<bool>,
    /// Expires today or within this many days, counted from today in Manila
    /// (W2.12, D-160).
    pub expires_within: Option<i64>,
    /// Whether it has an Official Version, whatever the reason (D-158).
    pub official: Option<bool>,
    /// Needs `document_type`: a field belongs to one type.
    pub field: Option<FieldIs>,
    /// The same, for a range of its values.
    pub within: Option<FieldWithin>,
}

/// What the list is sorted by. Documents without that detail always come
/// last; equal ones follow by title.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    Title,
    Reference,
    #[default]
    DocumentDate,
    ExpiryDate,
    EventDate,
    /// By currency first, PHP leading, since amounts are never converted.
    Amount,
}

impl Sort {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Reference => "reference",
            Self::DocumentDate => "document_date",
            Self::ExpiryDate => "expiry_date",
            Self::EventDate => "event_date",
            Self::Amount => "amount",
        }
    }

    /// Whether the list starts from the end when no direction is asked for:
    /// text from A, the next to expire first, and the newest or largest
    /// first for the rest.
    const fn starts_descending(self) -> bool {
        matches!(self, Self::DocumentDate | Self::EventDate | Self::Amount)
    }
}

/// The list's order; newest document date first by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Order {
    pub by: Sort,
    pub descending: bool,
}

impl Default for Order {
    fn default() -> Self {
        Self {
            by: Sort::DocumentDate,
            descending: true,
        }
    }
}

/// One Document in the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Listed {
    pub id: Ulid,
    pub title: String,
    pub type_id: Ulid,
    pub type_name: String,
    pub reference: Option<String>,
    pub document_date: Option<Date>,
    /// An exact decimal with two places, as text.
    pub amount: Option<String>,
    pub currency: Option<String>,
    pub expiry_date: Option<Date>,
    pub event_date: Option<Date>,
    pub sensitivity: Option<Sensitivity>,
    pub paper_original: Option<PaperOriginal>,
    pub expired: bool,
    /// Whether it has an Official Version. Without one the list says so in
    /// the same words whatever the reason (D-053, D-158).
    pub official: bool,
    /// The number of its newest Draft when that is newer than the Official
    /// Version, for someone who contributes to the Folder. For View it is
    /// always none, so nothing says that a Draft exists.
    pub waiting_draft: Option<i32>,
    /// How many Documents match in all, on every row.
    #[serde(skip)]
    pub(crate) total: i64,
}

/// One page of the list, with how many Documents match in all.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Page {
    pub documents: Vec<Listed>,
    pub total: i64,
    /// The page shown, from 1: the last one when a later one was asked for.
    pub page: i64,
}

/// Which way a list goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Asc,
    Desc,
}

/// Yes or no, as an address says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Yes,
    No,
}

/// The most days ahead a list can look for an expiry date: ten years.
pub const MOST_DAYS: i64 = 3650;

/// What an address says for "nobody has recorded one".
pub const UNSET: &str = "unset";

/// The filters, order and page as an address asks for them (W2.13, D-158),
/// under the names it uses. People keep and share addresses, so a value that
/// does not fit is dropped rather than refused: [`Asked::fitted`] leaves what
/// is really applied, which the page shows and builds its links from.
///
/// A saved filter (W2.12) keeps one, without the page.
#[laravel::query]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Asked {
    #[serde(rename = "type")]
    pub document_type: Option<Ulid>,
    pub dated_from: Option<Date>,
    pub dated_to: Option<Date>,
    pub expires_from: Option<Date>,
    pub expires_to: Option<Date>,
    pub event_from: Option<Date>,
    pub event_to: Option<Date>,
    #[validate(max_length(255))]
    pub reference: Option<String>,
    /// The currency of the range of amounts; PHP when only a range is given.
    pub currency: Option<String>,
    pub amount_from: Option<String>,
    pub amount_to: Option<String>,
    /// A sensitivity label, or `unset`.
    pub sensitivity: Option<String>,
    /// `kept`, `none` or `unset`.
    pub paper: Option<String>,
    pub expired: Option<Answer>,
    /// In how many days from today at most it expires (W2.12, D-160).
    pub expires_within: Option<i64>,
    /// Whether it has an Official Version.
    pub official: Option<Answer>,
    /// One of the chosen type's fields, with the exact value to find.
    pub field: Option<Ulid>,
    #[validate(max_length(1000))]
    pub value: Option<String>,
    /// Instead of `value`: from where, and up to where (W9.7).
    #[validate(max_length(1000))]
    pub value_from: Option<String>,
    #[validate(max_length(1000))]
    pub value_to: Option<String>,
    pub value_currency: Option<String>,
    pub sort: Option<Sort>,
    pub direction: Option<Direction>,
    #[default = 1]
    pub page: i64,
}

impl Asked {
    /// These without what does not fit: a type the company does not have, a
    /// field that is not the type's or a value it cannot hold, a date no
    /// record has, an amount that is not a number. What is left is written
    /// one way ("1,234.5" becomes "1234.5").
    ///
    /// # Errors
    ///
    /// Returns the database's error.
    pub async fn fitted(self, tx: &mut Transaction<'_>) -> laravel::Result<Self> {
        let document_type = match self.document_type {
            Some(id) => document_types::named(tx, id).await?,
            None => None,
        };
        Ok(self.fitting(document_type.as_ref()))
    }

    /// As [`fitted`](Self::fitted), once the type these name is looked up.
    #[must_use]
    pub fn fitting(self, document_type: Option<&DocumentType>) -> Self {
        let date = |date: Option<Date>| date.filter(|date| YEARS.contains(&date.year()));
        let number =
            |text: Option<String>| text.and_then(|text| document_types::decimal(text.trim(), 2));
        // Text the database can hold at all.
        let text = |text: Option<String>| text.filter(|text| !text.contains('\0'));
        let known = |currency: &String| CURRENCIES.contains(&currency.as_str());

        let (mut currency, mut amount_from, mut amount_to) = (
            self.currency,
            number(self.amount_from),
            number(self.amount_to),
        );
        if currency.as_ref().is_some_and(|currency| !known(currency)) {
            (currency, amount_from, amount_to) = (None, None, None);
        } else if currency.is_none() && (amount_from.is_some() || amount_to.is_some()) {
            currency = Some("PHP".to_owned());
        }

        let value_currency = self.value_currency.filter(known);
        let value = text(self.value).filter(|value| {
            self.field.is_some_and(|field| {
                let is = FieldIs {
                    field,
                    value: value.clone(),
                    currency: None,
                };
                look_for(document_type, &is).is_ok()
            })
        });
        // An address with both asks for the value.
        let kind = field_of(document_type, self.field)
            .filter(|_| value.is_none())
            .map(|field| field.kind);
        let end = |text: Option<String>| Some(End::read(kind?, &text?)?.to_string());
        let (value_from, value_to) = (end(self.value_from), end(self.value_to));
        let (field, value_currency) =
            if value.is_some() || value_from.is_some() || value_to.is_some() {
                (self.field, value_currency)
            } else {
                (None, None)
            };

        Self {
            document_type: document_type.map(|document_type| document_type.id),
            dated_from: date(self.dated_from),
            dated_to: date(self.dated_to),
            expires_from: date(self.expires_from),
            expires_to: date(self.expires_to),
            event_from: date(self.event_from),
            event_to: date(self.event_to),
            reference: text(self.reference),
            currency,
            amount_from,
            amount_to,
            sensitivity: self
                .sensitivity
                .filter(|text| recorded::<Sensitivity>(text).is_some()),
            paper: self
                .paper
                .filter(|text| recorded::<PaperOriginal>(text).is_some()),
            expired: self.expired,
            expires_within: self
                .expires_within
                .filter(|days| (1..=MOST_DAYS).contains(days)),
            official: self.official,
            field,
            value,
            value_from,
            value_to,
            value_currency,
            sort: self.sort,
            direction: self.direction,
            page: self.page.max(1),
        }
    }

    /// The Documents to list. Ask a [fitted](Asked::fitted) address: one
    /// that is not may name a field the list refuses.
    #[must_use]
    pub fn filter(&self) -> Filter {
        let number = |text: &Option<String>| text.as_ref().and_then(|text| text.parse().ok());
        Filter {
            document_type: self.document_type,
            document_date: Dates {
                from: self.dated_from,
                to: self.dated_to,
            },
            expiry_date: Dates {
                from: self.expires_from,
                to: self.expires_to,
            },
            event_date: Dates {
                from: self.event_from,
                to: self.event_to,
            },
            amount: self.currency.clone().map(|currency| Amounts {
                currency,
                from: number(&self.amount_from),
                to: number(&self.amount_to),
            }),
            reference: self.reference.clone(),
            sensitivity: self.sensitivity.as_deref().and_then(recorded),
            paper_original: self.paper.as_deref().and_then(recorded),
            expired: self.expired.map(|answer| answer == Answer::Yes),
            expires_within: self.expires_within,
            official: self.official.map(|answer| answer == Answer::Yes),
            field: self
                .field
                .zip(self.value.clone())
                .map(|(field, value)| FieldIs {
                    field,
                    value,
                    currency: self.value_currency.clone(),
                }),
            within: self
                .field
                .filter(|_| self.value_from.is_some() || self.value_to.is_some())
                .map(|field| FieldWithin {
                    field,
                    from: self.value_from.clone(),
                    to: self.value_to.clone(),
                    currency: self.value_currency.clone(),
                }),
        }
    }

    /// The order to list them in.
    #[must_use]
    pub fn order(&self) -> Order {
        let by = self.sort.unwrap_or_default();
        Order {
            by,
            descending: self.direction.map_or(by.starts_descending(), |direction| {
                direction == Direction::Desc
            }),
        }
    }
}

/// What an address asks of something a Document may have recorded.
fn recorded<T: DeserializeOwned>(text: &str) -> Option<Recorded<T>> {
    if text == UNSET {
        return Some(Recorded::Nothing);
    }
    serde_json::from_value(Value::String(text.to_owned()))
        .ok()
        .map(Recorded::Is)
}

/// What a field filter looks for, by how it is compared: one text, or from
/// one number or day to another.
#[derive(Debug, Default)]
pub(crate) struct Wanted {
    pub field: Option<Ulid>,
    pub text: Option<String>,
    pub least: Option<Decimal>,
    pub most: Option<Decimal>,
    pub from: Option<Date>,
    pub to: Option<Date>,
    pub currency: Option<String>,
}

/// One end of a range, read as its field's kind.
enum End {
    Number(Decimal),
    Day(Date),
}

impl End {
    /// None when it is not one, or the kind has no order to speak of.
    fn read(kind: Kind, text: &str) -> Option<Self> {
        let text = text.trim();
        match kind {
            Kind::Number | Kind::Amount => {
                let places = if kind == Kind::Amount { 2 } else { 6 };
                let number = document_types::decimal(text, places)?.parse().ok()?;
                Some(Self::Number(number))
            }
            Kind::Date => {
                let day: Date = text.parse().ok()?;
                YEARS.contains(&day.year()).then_some(Self::Day(day))
            }
            Kind::Text | Kind::Choice | Kind::YesNo => None,
        }
    }
}

impl fmt::Display for End {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(number) => number.fmt(f),
            Self::Day(day) => day.fmt(f),
        }
    }
}

/// Page `page` of the Documents in `folder` that match `filter`, for someone
/// who can View it.
///
/// # Errors
///
/// Returns 404 when they cannot, a form error for a field filter that does
/// not fit its field, or the database's error.
pub async fn page(
    tx: &mut Transaction<'_>,
    gate: &mut Gate,
    folder: Ulid,
    filter: &Filter,
    order: Order,
    page: i64,
) -> laravel::Result<Page> {
    let wanted = wanted(tx, filter).await?;
    // As far as a page can be skipped to; past the end is the last page.
    let mut page = page.clamp(1, i64::MAX / PER_PAGE);
    let mut documents = gate
        .documents(tx, folder, filter, &wanted, order, (page, PER_PAGE))
        .await?;
    if documents.is_empty() && page > 1 {
        // Past the end, for example after a filter was narrowed: the last
        // page, found from the first one's total.
        let first = gate
            .documents(tx, folder, filter, &wanted, order, (1, PER_PAGE))
            .await?;
        page = total(&first).saturating_sub(1) / PER_PAGE + 1;
        documents = if page > 1 {
            gate.documents(tx, folder, filter, &wanted, order, (page, PER_PAGE))
                .await?
        } else {
            first
        };
    }
    Ok(Page {
        total: total(&documents),
        documents,
        page,
    })
}

/// How many Documents in `folder` match `filter`, for someone who can View
/// it: the total of the list itself, so a count beside a filter can never
/// say more than the list would (W2.12, D-056, D-160).
///
/// # Errors
///
/// As [`page`].
pub async fn count(
    tx: &mut Transaction<'_>,
    gate: &mut Gate,
    folder: Ulid,
    filter: &Filter,
) -> laravel::Result<i64> {
    let wanted = wanted(tx, filter).await?;
    let first = gate
        .documents(tx, folder, filter, &wanted, Order::default(), (1, 1))
        .await?;
    Ok(total(&first))
}

fn total(documents: &[Listed]) -> i64 {
    documents.first().map_or(0, |first| first.total)
}

/// What the field filter looks for, read as the field's own kind.
async fn wanted(tx: &mut Transaction<'_>, filter: &Filter) -> laravel::Result<Wanted> {
    if filter.field.is_none() && filter.within.is_none() {
        return Ok(Wanted::default());
    }
    let document_type = match filter.document_type {
        Some(id) => document_types::named(tx, id).await?,
        None => None,
    };
    let document_type = document_type.as_ref();
    let wanted = match (&filter.field, &filter.within) {
        (Some(is), None) => look_for(document_type, is),
        (None, Some(within)) => look_within(document_type, within),
        // The two would narrow each other in ways no screen can show.
        _ => Err(ONE_OF_THEM.to_owned()),
    };
    match wanted {
        Ok(wanted) => Ok(wanted),
        Err(message) => invalid!(field => message),
    }
}

const NOT_ITS_FIELD: &str = "Choose a field of the chosen type.";
const ONE_OF_THEM: &str = "Look for one value of a field or for a range of them, not both.";

fn field_of(document_type: Option<&DocumentType>, field: Option<Ulid>) -> Option<&Field> {
    document_type?
        .fields
        .iter()
        .find(|each| Some(each.id) == field)
}

/// The value `is` asks for in a field of `document_type`, or what is wrong
/// with it.
fn look_for(document_type: Option<&DocumentType>, is: &FieldIs) -> Result<Wanted, String> {
    let field = field_of(document_type, Some(is.field)).ok_or(NOT_ITS_FIELD)?;
    let value = is.value.trim();
    let mut wanted = Wanted {
        field: Some(field.id),
        ..Wanted::default()
    };
    match field.kind {
        Kind::Number | Kind::Amount => {
            let within = FieldWithin {
                field: is.field,
                from: Some(value.to_owned()),
                to: Some(value.to_owned()),
                currency: is.currency.clone(),
            };
            return look_within(document_type, &within);
        }
        // Kept as true and false.
        Kind::YesNo => {
            wanted.text = Some(
                match value {
                    "yes" => "true",
                    "no" => "false",
                    _ => return Err(format!("Choose yes or no for {}.", field.label)),
                }
                .to_owned(),
            );
        }
        Kind::Text | Kind::Date | Kind::Choice => wanted.text = Some(value.to_owned()),
    }
    Ok(wanted)
}

/// The range `within` asks for in a field of `document_type`, or what is
/// wrong with it.
fn look_within(
    document_type: Option<&DocumentType>,
    within: &FieldWithin,
) -> Result<Wanted, String> {
    let field = field_of(document_type, Some(within.field)).ok_or(NOT_ITS_FIELD)?;
    let label = &field.label;
    let mut wanted = Wanted {
        field: Some(field.id),
        ..Wanted::default()
    };
    match field.kind {
        Kind::Number | Kind::Amount => {
            if field.kind == Kind::Amount {
                let currency = within.currency.clone();
                wanted.currency = Some(currency.unwrap_or_else(|| "PHP".to_owned()));
            }
        }
        Kind::Date => {}
        Kind::Text | Kind::Choice | Kind::YesNo => {
            return Err(format!("{label} has no range: look for one value."));
        }
    }
    for (text, number, day) in [
        (&within.from, &mut wanted.least, &mut wanted.from),
        (&within.to, &mut wanted.most, &mut wanted.to),
    ] {
        let Some(text) = text else { continue };
        match End::read(field.kind, text) {
            Some(End::Number(end)) => *number = Some(end),
            Some(End::Day(end)) => *day = Some(end),
            None if field.kind == Kind::Date => {
                return Err(format!("Enter {label} as a date from 1900 to 2100."));
            }
            None => return Err(format!("Enter {label} as a number, such as 1,234.50.")),
        }
    }
    Ok(wanted)
}
