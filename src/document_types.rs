//! Document types (W2.3, D-153): each company's copies of the 22 presets
//! and the types it adds, with their fields.
//!
//! A type's fields are asked for when filing; their values sit on the
//! Document as JSON keyed by each field's id, so a renamed field keeps its
//! values. [`values`] turns what the filing form sent into that JSON, with a
//! message for each value that does not fit; the database refuses anything
//! that slips past it (database/sql/0025_document_types.sql).

use std::collections::BTreeMap;

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::validation::InvalidInput;
use serde::Serialize;
use serde_json::{Map, Value, json};

/// The kinds of a type field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Text,
    Number,
    Amount,
    Date,
    Choice,
    YesNo,
}

impl Kind {
    pub const ALL: [Self; 6] = [
        Self::Text,
        Self::Number,
        Self::Amount,
        Self::Date,
        Self::Choice,
        Self::YesNo,
    ];

    /// The name the database stores.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Number => "number",
            Self::Amount => "amount",
            Self::Date => "date",
            Self::Choice => "choice",
            Self::YesNo => "yes_no",
        }
    }

    /// The kind a stored name stands for.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// The currencies an amount may be in; PHP unless chosen (D-153).
pub const CURRENCIES: [&str; 9] = [
    "PHP", "USD", "EUR", "JPY", "SGD", "HKD", "CNY", "AUD", "GBP",
];

/// The longest text value (D-153).
const TEXT_MOST: usize = 500;

/// A field of a Document type.
#[derive(Clone, Debug, Serialize)]
pub struct Field {
    pub id: Ulid,
    pub label: String,
    pub kind: Kind,
    /// A choice's options in order; empty for every other kind.
    pub options: Vec<String>,
    pub retired: bool,
    /// The preset field it is, which never changes; none for an added one.
    pub preset_key: Option<String>,
}

/// A Document type, with its fields in order.
#[derive(Clone, Debug, Serialize)]
pub struct DocumentType {
    pub id: Ulid,
    pub name: String,
    pub aliases: Vec<String>,
    pub default_file_as: String,
    /// The preset it is, which never changes; none for an added type.
    pub preset_key: Option<String>,
    pub retired: bool,
    pub fields: Vec<Field>,
}

#[derive(db::FromRow)]
struct TypeRow {
    id: Ulid,
    name: String,
    #[db(json)]
    aliases: Vec<String>,
    default_file_as: String,
    preset_key: Option<String>,
    retired: bool,
}

#[derive(db::FromRow)]
struct FieldRow {
    id: Ulid,
    type_id: Ulid,
    label: String,
    kind: String,
    #[db(json)]
    options: Vec<String>,
    retired: bool,
    preset_key: Option<String>,
}

/// Every Document type of the company of `tx`, by name, each with its
/// fields in order. Retired types and fields are included and marked.
///
/// # Errors
///
/// Returns the query's error, or an error for a kind this code does not
/// know.
pub async fn all(tx: &mut Transaction<'_>) -> laravel::Result<Vec<DocumentType>> {
    let types = db::query!(
        tx,
        "SELECT t.id, t.name, to_jsonb(t.aliases) AS aliases, t.default_file_as, t.preset_key,
                t.retired_at IS NOT NULL AS retired
         FROM document_types t
         ORDER BY lower(t.name), t.id"
    )
    .select_as::<TypeRow>()
    .await?;
    let fields = db::query!(
        tx,
        "SELECT f.id, f.type_id, f.label, f.kind, to_jsonb(f.options) AS options,
                f.retired_at IS NOT NULL AS retired, f.preset_key
         FROM document_type_fields f
         ORDER BY f.type_id, f.position, f.id"
    )
    .select_as::<FieldRow>()
    .await?;
    let mut by_type: BTreeMap<Ulid, Vec<Field>> = BTreeMap::new();
    for row in fields {
        let kind = Kind::from_name(&row.kind)
            .ok_or_else(|| laravel::Error::msg(format!("no field kind {}", row.kind)))?;
        by_type.entry(row.type_id).or_default().push(Field {
            id: row.id,
            label: row.label,
            kind,
            options: row.options,
            retired: row.retired,
            preset_key: row.preset_key,
        });
    }
    Ok(types
        .into_iter()
        .map(|row| DocumentType {
            fields: by_type.remove(&row.id).unwrap_or_default(),
            id: row.id,
            name: row.name,
            aliases: row.aliases,
            default_file_as: row.default_file_as,
            preset_key: row.preset_key,
            retired: row.retired,
        })
        .collect())
}

/// The types offered when filing: those not retired, each with the fields
/// not retired.
///
/// # Errors
///
/// Returns the query's error.
pub async fn offered(tx: &mut Transaction<'_>) -> laravel::Result<Vec<DocumentType>> {
    let mut types = all(tx).await?;
    types.retain(|document_type| !document_type.retired);
    for document_type in &mut types {
        document_type.fields.retain(|field| !field.retired);
    }
    Ok(types)
}

/// The values of `document_type`'s fields from a filing form, as the JSON
/// the Document keeps: `details` holds each field's value by field id, as
/// typed, and `currencies` an amount's currency (PHP when none is chosen).
/// A blank value is left out. Each value that does not fit gets a message
/// under `details.<field id>`; a key that is not one of the type's fields
/// offered for filing gets one under `details`.
///
/// # Errors
///
/// Returns the messages when any value does not fit.
pub fn values(
    document_type: &DocumentType,
    details: &BTreeMap<String, Option<String>>,
    currencies: &BTreeMap<String, Option<String>>,
) -> Result<Value, InvalidInput> {
    let mut errors = InvalidInput::new();
    let mut values = Map::new();
    for (key, value) in details {
        let Some(field) = document_type
            .fields
            .iter()
            .find(|field| !field.retired && field.id.to_string() == *key)
        else {
            errors.add("details", "Fill in the details of the chosen type again.");
            continue;
        };
        let Some(value) = value.as_deref().map(str::trim).filter(|v| !v.is_empty()) else {
            continue;
        };
        let currency = currencies.get(key).and_then(Option::as_deref);
        match fit(field, value, currency) {
            Ok(fitted) => {
                values.insert(key.clone(), fitted);
            }
            Err(message) => {
                errors.add(format!("details.{key}"), message);
            }
        }
    }
    if errors.is_empty() {
        Ok(Value::Object(values))
    } else {
        Err(errors)
    }
}

/// One value as its field's kind keeps it, or what to tell the person.
fn fit(field: &Field, value: &str, currency: Option<&str>) -> Result<Value, String> {
    match field.kind {
        Kind::Text => {
            if value.chars().count() > TEXT_MOST {
                return Err(format!("Keep {} to {TEXT_MOST} characters.", field.label));
            }
            Ok(json!(value))
        }
        Kind::Number => decimal(value, 6)
            .map(|number| json!(number))
            .ok_or_else(|| format!("Enter {} as a number, such as 1234.5.", field.label)),
        Kind::Amount => {
            let Some(amount) = decimal(value, 2) else {
                return Err(format!(
                    "Enter {} as an amount, such as 1,234.50.",
                    field.label
                ));
            };
            let currency = currency
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .unwrap_or("PHP");
            if !CURRENCIES.contains(&currency) {
                return Err(format!(
                    "Choose the currency of {} from the list.",
                    field.label
                ));
            }
            Ok(json!({ "amount": amount, "currency": currency }))
        }
        Kind::Date => value
            .parse::<laravel::time::civil::Date>()
            .ok()
            .filter(|date| date.to_string() == value)
            .map(|_| json!(value))
            .ok_or_else(|| format!("Enter {} as a date, YYYY-MM-DD.", field.label)),
        Kind::Choice => {
            if field.options.iter().any(|option| option == value) {
                Ok(json!(value))
            } else {
                Err(format!("Choose {} from the list.", field.label))
            }
        }
        Kind::YesNo => match value {
            "yes" => Ok(json!(true)),
            "no" => Ok(json!(false)),
            _ => Err(format!("Choose yes or no for {}.", field.label)),
        },
    }
}

/// An exact decimal with at most `places` decimal places and 15 digits
/// before the point, as text the database keeps (never floating point).
/// Thousands separators are allowed: "1,234.50" is "1234.50".
fn decimal(value: &str, places: usize) -> Option<String> {
    let plain: String = value.chars().filter(|c| *c != ',').collect();
    let digits = plain.strip_prefix('-').unwrap_or(&plain);
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (digits, None),
    };
    let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !all_digits(whole) || whole.len() > 15 {
        return None;
    }
    if let Some(fraction) = fraction
        && (!all_digits(fraction) || fraction.len() > places)
    {
        return None;
    }
    Some(plain)
}

/// The type named `id` among `types`, if it is offered for filing.
#[must_use]
pub fn find(types: &[DocumentType], id: Ulid) -> Option<&DocumentType> {
    types.iter().find(|document_type| document_type.id == id)
}
