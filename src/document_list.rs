//! A Folder's list of Documents (W2.5, D-156, D-071): filtered by type, by
//! a range of each standard date or of amounts in one currency, by reference
//! and by the exact value of one of the chosen type's fields, by its
//! sensitivity label, its paper original and whether it has expired (W2.6,
//! D-157), and sorted by a standard detail. The Folder list page draws it with W2.13, and saved
//! filters (W2.12) keep a [`Filter`].
//!
//! It holds the Documents directly in the Folder, as the Folder's count does
//! (D-154), for someone who can View it. The query itself is
//! `access::Gate::documents`, which joins the Folder check.

use laravel::db::{self, Transaction};
use laravel::numeric::Decimal;
use laravel::str::Ulid;
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde::Serialize;

use crate::access::Gate;
use crate::details::PaperOriginal;
use crate::document_types::{self, Kind};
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
    /// Needs `document_type`: a field belongs to one type.
    pub field: Option<FieldIs>,
}

/// What the list is sorted by. Documents without that detail always come
/// last; equal ones follow by title.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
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
}

/// The list's order; newest document date first by default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// The value a field filter looks for, by how it is compared.
#[derive(Debug, Default)]
pub(crate) struct Wanted {
    pub field: Option<Ulid>,
    pub text: Option<String>,
    pub number: Option<Decimal>,
    pub currency: Option<String>,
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
    let mut page = page.max(1);
    let mut documents = gate
        .documents(tx, folder, filter, &wanted, order, page)
        .await?;
    if documents.is_empty() && page > 1 {
        // Past the end, for example after a filter was narrowed: the last
        // page, found from the first one's total.
        let first = gate
            .documents(tx, folder, filter, &wanted, order, 1)
            .await?;
        page = total(&first).saturating_sub(1) / PER_PAGE + 1;
        documents = if page > 1 {
            gate.documents(tx, folder, filter, &wanted, order, page)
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

fn total(documents: &[Listed]) -> i64 {
    documents.first().map_or(0, |first| first.total)
}

/// What the field filter looks for, read as the field's own kind.
async fn wanted(tx: &mut Transaction<'_>, filter: &Filter) -> laravel::Result<Wanted> {
    let Some(is) = &filter.field else {
        return Ok(Wanted::default());
    };
    let document_type = match filter.document_type {
        Some(id) => document_types::named(tx, id).await?,
        None => None,
    };
    let Some(field) = document_type
        .as_ref()
        .and_then(|t| t.fields.iter().find(|field| field.id == is.field))
    else {
        invalid!(field => "Choose a field of the chosen type.");
    };
    let value = is.value.trim();
    let mut wanted = Wanted {
        field: Some(field.id),
        ..Wanted::default()
    };
    match field.kind {
        Kind::Number | Kind::Amount => {
            let places = if field.kind == Kind::Amount { 2 } else { 6 };
            let number = document_types::decimal(value, places)
                .and_then(|number| number.parse::<Decimal>().ok());
            if number.is_none() {
                invalid!(field => format!("Enter {} as a number, such as 1,234.50.", field.label));
            }
            wanted.number = number;
            if field.kind == Kind::Amount {
                wanted.currency = Some(is.currency.clone().unwrap_or_else(|| "PHP".to_owned()));
            }
        }
        // Kept as true and false.
        Kind::YesNo => {
            wanted.text = Some(if value == "yes" { "true" } else { "false" }.to_owned());
        }
        Kind::Text | Kind::Date | Kind::Choice => wanted.text = Some(value.to_owned()),
    }
    Ok(wanted)
}
