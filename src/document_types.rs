//! Document types (W2.3, D-153): each company's copies of the 22 presets
//! and the types it adds, with their fields.
//!
//! A type's fields are asked for when filing; their values sit on the
//! Document as JSON keyed by each field's id, so a renamed field keeps its
//! values. [`values`] turns what the filing form sent into that JSON, with a
//! message for each value that does not fit; the database refuses anything
//! that slips past it (database/sql/0025_document_types.sql).

use std::collections::{BTreeMap, BTreeSet};

use laravel::Enum;
use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::validation::{InvalidInput, invalid};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::activity::{self, Event};
use crate::sensitivity::Sensitivity;
use crate::tenancy;

/// The kinds of a type field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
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
    /// The sensitivity label filing starts with (W2.6, D-157).
    pub default_sensitivity: Option<Sensitivity>,
    /// The issue statuses its Versions may have, in order; none for most.
    pub issue_statuses: Vec<String>,
    /// Hints for the person filing, which never fill anything in.
    pub usually_on_paper: bool,
    pub usually_expires: bool,
    /// How many days before their expiry date its Documents are reminded of,
    /// the longest first; none for never (W10.2, D-229).
    pub remind_days: Vec<i32>,
    /// The preset it is, which never changes; none for an added type.
    pub preset_key: Option<String>,
    pub retired: bool,
    /// Its Versions need approval before they are Official (W10.1, D-233).
    pub needs_approval: bool,
    pub fields: Vec<Field>,
}

impl DocumentType {
    /// How a file of this type is filed when `wanted` was asked for: one that
    /// needs approval starts as a Draft.
    #[must_use]
    pub fn files_as<'a>(&self, wanted: &'a str) -> &'a str {
        if self.needs_approval { "draft" } else { wanted }
    }
}

#[derive(db::FromRow)]
struct TypeRow {
    id: Ulid,
    name: String,
    #[db(json)]
    aliases: Vec<String>,
    default_file_as: String,
    default_sensitivity: Option<Sensitivity>,
    #[db(json)]
    issue_statuses: Vec<String>,
    usually_on_paper: bool,
    usually_expires: bool,
    #[db(json)]
    remind_days: Vec<i32>,
    preset_key: Option<String>,
    retired: bool,
    needs_approval: bool,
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
    load(tx, None).await
}

/// The types of the company of `tx`, or only the one named `only`.
async fn load(tx: &mut Transaction<'_>, only: Option<Ulid>) -> laravel::Result<Vec<DocumentType>> {
    let types = db::query!(
        tx,
        "SELECT t.id, t.name, to_jsonb(t.aliases) AS aliases, t.default_file_as, t.default_sensitivity,
                to_jsonb(t.issue_statuses) AS issue_statuses, t.usually_on_paper, t.usually_expires,
                to_jsonb(t.remind_days) AS remind_days, t.preset_key,
                t.retired_at IS NOT NULL AS retired,
                EXISTS (SELECT 1 FROM document_type_steps s
                        WHERE s.company_id = t.company_id AND s.type_id = t.id) AS needs_approval
         FROM document_types t
         WHERE t.id = coalesce({only}, t.id)
         ORDER BY lower(t.name), t.id"
    )
    .select_as::<TypeRow>()
    .await?;
    let fields = db::query!(
        tx,
        "SELECT f.id, f.type_id, f.label, f.kind, to_jsonb(f.options) AS options,
                f.retired_at IS NOT NULL AS retired, f.preset_key
         FROM document_type_fields f
         WHERE f.type_id = coalesce({only}, f.type_id)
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
            default_sensitivity: row.default_sensitivity,
            issue_statuses: row.issue_statuses,
            usually_on_paper: row.usually_on_paper,
            usually_expires: row.usually_expires,
            remind_days: row.remind_days,
            preset_key: row.preset_key,
            retired: row.retired,
            needs_approval: row.needs_approval,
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

/// The types a Document of type `current` can have: those [`offered`], and
/// its own though that is retired, which it may keep (W2.5, D-156).
///
/// # Errors
///
/// Returns the query's error.
pub async fn for_document(
    tx: &mut Transaction<'_>,
    current: Ulid,
) -> laravel::Result<Vec<DocumentType>> {
    let mut types = all(tx).await?;
    types.retain(|document_type| !document_type.retired || document_type.id == current);
    for document_type in &mut types {
        document_type.fields.retain(|field| !field.retired);
    }
    Ok(types)
}

/// The type with this id in the company of `tx`, retired or not, with every
/// field; none for another company's.
///
/// # Errors
///
/// Returns the query's error.
pub async fn named(tx: &mut Transaction<'_>, id: Ulid) -> laravel::Result<Option<DocumentType>> {
    Ok(load(tx, Some(id)).await?.pop())
}

/// Keep the type `id` and its fields as they are until the transaction ends,
/// for a Document about to be given it (D-176). Read the type afterwards: it
/// may be retired or gone already.
///
/// # Errors
///
/// Returns the query's error.
pub async fn keep(tx: &mut Transaction<'_>, id: Ulid) -> laravel::Result<()> {
    db::query!(
        tx,
        "SELECT id FROM document_types WHERE id = {id} FOR SHARE"
    )
    .select()
    .await?;
    Ok(())
}

/// What a type that is not offered is told: the same for another company's,
/// a retired one or nonsense.
pub const NOT_OFFERED: &str = "Choose a document type from the list.";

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
    let values = revised(document_type, &Map::new(), details, currencies, &mut errors);
    if errors.is_empty() {
        Ok(Value::Object(values))
    } else {
        Err(errors)
    }
}

/// `stored`, the values a Document of `document_type` has, as an edit form
/// changes them (W2.5, D-156). A field the form leaves out keeps its value,
/// and one sent blank is cleared. A value in a retired field, or a choice no
/// longer offered, may be kept or cleared but not set anew. The messages for
/// values that do not fit go to `errors`, as [`values`] says.
#[must_use]
pub fn revised(
    document_type: &DocumentType,
    stored: &Map<String, Value>,
    details: &BTreeMap<String, Option<String>>,
    currencies: &BTreeMap<String, Option<String>>,
    errors: &mut InvalidInput,
) -> Map<String, Value> {
    let mut values = stored.clone();
    for (key, value) in details {
        let before = stored.get(key);
        let Some(field) = document_type
            .fields
            .iter()
            .find(|field| field.id.to_string() == *key && (!field.retired || before.is_some()))
        else {
            errors.add("details", "Fill in the details of the chosen type again.");
            continue;
        };
        let Some(value) = value.as_deref().map(str::trim).filter(|v| !v.is_empty()) else {
            values.remove(key);
            continue;
        };
        // An amount keeps its currency unless another is chosen.
        let currency = currencies
            .get(key)
            .and_then(Option::as_deref)
            .or_else(|| before.and_then(|b| b["currency"].as_str()));
        if before.is_some_and(|before| unchanged(field, value, currency, before)) {
            continue;
        }
        if field.retired {
            errors.add(
                format!("details.{key}"),
                format!("{} is retired: keep its value or clear it.", field.label),
            );
            continue;
        }
        match fit(field, value, currency) {
            Ok(fitted) => {
                values.insert(key.clone(), fitted);
            }
            Err(message) => {
                errors.add(format!("details.{key}"), message);
            }
        }
    }
    values
}

/// Whether what was typed is the value the field already has, whatever its
/// options are now: "1,234.50" is 1234.5.
fn unchanged(field: &Field, value: &str, currency: Option<&str>, before: &Value) -> bool {
    match field.kind {
        Kind::Number => same_number(Some(value), before.as_str()),
        Kind::Amount => {
            currency == before["currency"].as_str()
                && same_number(Some(value), before["amount"].as_str())
        }
        Kind::Choice => before.as_str() == Some(value),
        Kind::Text | Kind::Date | Kind::YesNo => {
            fit(field, value, currency).is_ok_and(|fitted| fitted == *before)
        }
    }
}

fn same_number(typed: Option<&str>, stored: Option<&str>) -> bool {
    let plain = |text: &str| {
        decimal(text, 6).map(|number| {
            let (sign, digits) = number
                .strip_prefix('-')
                .map_or(("", number.as_str()), |digits| ("-", digits));
            let digits = digits.trim_start_matches('0');
            let digits = if digits.contains('.') {
                digits.trim_end_matches('0').trim_end_matches('.')
            } else {
                digits
            };
            format!("{sign}{digits}")
        })
    };
    let typed = typed.and_then(plain);
    typed.is_some() && typed == stored.and_then(plain)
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
pub(crate) fn decimal(value: &str, places: usize) -> Option<String> {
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

// Changes by company admins (D-153). No password re-entry: a type changes
// nobody's access. Each change is one Activity log entry with the old and
// new values, read by admins only (the log's reader shows a subject it does
// not know to admins alone).

/// What a company admin sets on a type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub name: String,
    pub aliases: Vec<String>,
    pub default_file_as: String,
    pub default_sensitivity: Option<Sensitivity>,
    pub issue_statuses: Vec<String>,
    pub usually_on_paper: bool,
    pub usually_expires: bool,
    pub remind_days: Vec<i32>,
}

/// What a company admin sets on a field: its label, and a choice's options
/// in order (none for any other kind).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldSettings {
    pub label: String,
    pub options: Vec<String>,
}

const MOST_ALIASES: usize = 10;
const MOST_OPTIONS: usize = 50;
const MOST_STATUSES: usize = 20;
const MOST_REMINDERS: usize = 3;
const LONGEST_NAME: usize = 100;

pub const NAME_TAKEN: &str = "Another Document type already uses one of these names.";
pub const TYPE_LIMIT: &str =
    "A company can have at most 200 Document types. Delete one that is not used first.";
pub const LABEL_TAKEN: &str = "This type already has a field with that label.";
pub const FIELD_LIMIT: &str = "A Document type can have at most 40 fields.";
pub const PRESET_KEPT: &str = "A preset is never deleted. Retire it instead.";
pub const TYPE_IN_USE: &str =
    "A Document or an open request has this type, so it can only be retired.";
pub const PRESET_FIELD_KEPT: &str = "A preset's field is never deleted. Retire it instead.";
pub const FIELD_IN_USE: &str = "Documents have a value for this field, so it can only be retired.";
pub const ORDER_STALE: &str = "The fields changed meanwhile. Reload the page and try again.";

impl DocumentType {
    fn settings(&self) -> Settings {
        Settings {
            name: self.name.clone(),
            aliases: self.aliases.clone(),
            default_file_as: self.default_file_as.clone(),
            default_sensitivity: self.default_sensitivity,
            issue_statuses: self.issue_statuses.clone(),
            usually_on_paper: self.usually_on_paper,
            usually_expires: self.usually_expires,
            remind_days: self.remind_days.clone(),
        }
    }
}

impl Field {
    fn settings(&self) -> FieldSettings {
        FieldSettings {
            label: self.label.clone(),
            options: self.options.clone(),
        }
    }
}

/// A list typed into a form, tidied: each item trimmed, blanks left out.
fn tidy(items: &[String]) -> Vec<String> {
    items
        .iter()
        .map(|item| item.trim().to_owned())
        .filter(|item| !item.is_empty())
        .collect()
}

/// The first item that appears twice, whatever the capitals.
fn repeated(items: &[String]) -> Option<&String> {
    items.iter().enumerate().find_map(|(i, item)| {
        items[..i]
            .iter()
            .any(|earlier| earlier.to_lowercase() == item.to_lowercase())
            .then_some(item)
    })
}

/// How many days before the expiry date to remind, as typed: up to three
/// times, the longest first.
///
/// # Errors
///
/// Returns a message under `remind_days` for more than three, or for one
/// that is not a number of days up to a year.
pub fn remind_days(typed: &[String]) -> Result<Vec<i32>, InvalidInput> {
    let days: Option<BTreeSet<i32>> = tidy(typed)
        .iter()
        .map(|days| days.parse().ok().filter(|days| (0..=365).contains(days)))
        .collect();
    match days {
        Some(days) if days.len() <= MOST_REMINDERS => Ok(days.into_iter().rev().collect()),
        days => {
            let mut errors = InvalidInput::new();
            let wrong = if days.is_some() {
                "Remind at most three times."
            } else {
                "Enter days as whole numbers from 0 to 365, such as 60, 30, 7."
            };
            errors.add("remind_days", wrong);
            Err(errors)
        }
    }
}

/// A type's settings as typed into the form, tidied, or what to tell the
/// admin. The name is required and at most 100 characters already (the
/// form's rules).
///
/// # Errors
///
/// Returns a message under `aliases` for too many, too long or repeated
/// aliases, or one that repeats the name, and under `issue_statuses` for too
/// many, too long or repeated issue statuses.
pub fn settings(typed: &Settings) -> Result<Settings, InvalidInput> {
    let name = typed.name.trim().to_owned();
    let aliases = tidy(&typed.aliases);
    let issue_statuses = tidy(&typed.issue_statuses);
    let mut errors = InvalidInput::new();
    if aliases.len() > MOST_ALIASES {
        errors.add("aliases", format!("Give at most {MOST_ALIASES} aliases."));
    } else if aliases.iter().any(|a| a.chars().count() > LONGEST_NAME) {
        errors.add(
            "aliases",
            format!("Keep each alias to {LONGEST_NAME} characters."),
        );
    } else if let Some(alias) = repeated(&aliases) {
        errors.add("aliases", format!("“{alias}” is listed twice."));
    } else if let Some(alias) = aliases
        .iter()
        .find(|a| a.to_lowercase() == name.to_lowercase())
    {
        errors.add("aliases", format!("“{alias}” is already this type's name."));
    }
    if issue_statuses.len() > MOST_STATUSES {
        errors.add(
            "issue_statuses",
            format!("Give at most {MOST_STATUSES} issue statuses."),
        );
    } else if issue_statuses
        .iter()
        .any(|s| s.chars().count() > LONGEST_NAME)
    {
        errors.add(
            "issue_statuses",
            format!("Keep each issue status to {LONGEST_NAME} characters."),
        );
    } else if let Some(status) = repeated(&issue_statuses) {
        errors.add("issue_statuses", format!("“{status}” is listed twice."));
    }
    if errors.is_empty() {
        Ok(Settings {
            name,
            aliases,
            issue_statuses,
            ..typed.clone()
        })
    } else {
        Err(errors)
    }
}

/// A field's settings from the form, or what to tell the admin. A choice
/// needs its options; any other kind has none, whatever was sent.
///
/// # Errors
///
/// Returns a message under `options` for a choice without options, or with
/// too many, too long or repeated ones.
pub fn field_settings(
    label: &str,
    kind: Kind,
    options: &[String],
) -> Result<FieldSettings, InvalidInput> {
    let label = label.trim().to_owned();
    if kind != Kind::Choice {
        return Ok(FieldSettings {
            label,
            options: Vec::new(),
        });
    }
    let options = tidy(options);
    let mut errors = InvalidInput::new();
    if options.is_empty() {
        errors.add("options", "Give the choices, one per line.");
    } else if options.len() > MOST_OPTIONS {
        errors.add("options", format!("Give at most {MOST_OPTIONS} choices."));
    } else if options.iter().any(|o| o.chars().count() > LONGEST_NAME) {
        errors.add(
            "options",
            format!("Keep each choice to {LONGEST_NAME} characters."),
        );
    } else if let Some(option) = repeated(&options) {
        errors.add("options", format!("“{option}” is listed twice."));
    }
    if errors.is_empty() {
        Ok(FieldSettings { label, options })
    } else {
        Err(errors)
    }
}

/// The type `id` of the company of `tx`, with all its fields; 404 when the
/// company has no such type.
pub(crate) async fn one(tx: &mut Transaction<'_>, id: Ulid) -> laravel::Result<DocumentType> {
    // Held for the change, against a Document being given this type (D-176).
    db::query!(
        tx,
        "SELECT id FROM document_types WHERE id = {id} FOR UPDATE"
    )
    .select()
    .await?;
    match load(tx, Some(id)).await?.pop() {
        Some(document_type) => Ok(document_type),
        None => laravel::abort!(404),
    }
}

/// The field `field` of `document_type`; 404 when it has no such field.
fn field_of(document_type: &DocumentType, field: Ulid) -> laravel::Result<&Field> {
    match document_type.fields.iter().find(|f| f.id == field) {
        Some(found) => Ok(found),
        None => laravel::abort!(404),
    }
}

/// Refuses a name or alias that another type of the company already has,
/// naming it. The database refuses it as well (under a lock), for two
/// admins saving at once.
async fn refuse_clashes(
    tx: &mut Transaction<'_>,
    id: Option<Ulid>,
    settings: &Settings,
) -> laravel::Result<()> {
    let mut names = vec![settings.name.clone()];
    names.extend(settings.aliases.iter().cloned());
    let names = json!(names);
    let taken: Vec<String> = db::query!(
        tx,
        "SELECT DISTINCT lower(n) AS taken
         FROM document_types t, unnest(t.name || t.aliases) n
         WHERE t.id IS DISTINCT FROM {id}
           AND lower(n) IN (SELECT lower(x) FROM jsonb_array_elements_text({names}::jsonb) x)"
    )
    .select()
    .await?
    .iter()
    .map(|row| row.try_get("taken"))
    .collect::<Result<_, _>>()?;
    let is_taken = |text: &str| taken.contains(&text.to_lowercase());
    let mut errors = InvalidInput::new();
    if is_taken(&settings.name) {
        errors.add(
            "name",
            format!(
                "Another Document type is already called “{}”.",
                settings.name
            ),
        );
    }
    if let Some(alias) = settings.aliases.iter().find(|a| is_taken(a)) {
        errors.add(
            "aliases",
            format!("“{alias}” is already a name or alias of another Document type."),
        );
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.into())
    }
}

/// The database's refusals that a person can act on, as form errors.
pub(crate) fn translate(error: laravel::Error) -> laravel::Error {
    let text = format!("{error:#}");
    let (field, message) = if text.contains("another Document type is already called") {
        ("name", NAME_TAKEN)
    } else if text.contains("a company has at most 200 Document types") {
        ("name", TYPE_LIMIT)
    } else if text.contains("document_type_fields_one_label") {
        ("label", LABEL_TAKEN)
    } else if text.contains("a Document type has at most 40 fields") {
        ("label", FIELD_LIMIT)
    } else if text.contains("a Document type in use is never deleted") {
        ("document_type", TYPE_IN_USE)
    } else if text.contains("a field in use is never deleted") {
        ("field", FIELD_IN_USE)
    } else {
        return error;
    };
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

/// Add a Document type.
///
/// # Errors
///
/// A form error for a name or alias already taken, or past the limit of
/// 200 types; or the database's error.
pub async fn create(company: Ulid, actor: i64, settings: &Settings) -> laravel::Result<Ulid> {
    tenancy::within(company, async |tx| {
        refuse_clashes(tx, None, settings).await?;
        insert(tx, company, actor, settings).await
    })
    .await
    .map_err(translate)
}

/// Add a type, in a transaction of whoever calls this: what [`translate`]
/// makes of the database's refusals is theirs to say.
///
/// # Errors
///
/// Returns the database's error, also for a name that is taken.
pub(crate) async fn insert(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    settings: &Settings,
) -> laravel::Result<Ulid> {
    let id = str::ulid();
    let (aliases, statuses) = (json!(settings.aliases), json!(settings.issue_statuses));
    let days = json!(settings.remind_days);
    db::query!(
        tx,
        "INSERT INTO document_types (company_id, id, name, aliases, default_file_as, default_sensitivity,
                                     issue_statuses, usually_on_paper, usually_expires, remind_days, created_by)
         VALUES ({company}, {id}, {settings.name},
                 ARRAY(SELECT jsonb_array_elements_text({aliases}::jsonb)),
                 {settings.default_file_as}, {settings.default_sensitivity},
                 ARRAY(SELECT jsonb_array_elements_text({statuses}::jsonb)),
                 {settings.usually_on_paper}, {settings.usually_expires},
                 ARRAY(SELECT days::int FROM jsonb_array_elements_text({days}::jsonb) days), {actor})"
    )
    .insert()
    .await?;
    let event = Event::DocumentTypeCreated {
        document_type: id,
        settings,
    };
    activity::record(tx, company, Some(actor), &event).await?;
    Ok(id)
}

/// Change a type's settings: its name, aliases, defaults, issue statuses and
/// hints. A Version keeps an issue status taken out of the list, and a filed
/// Document its label.
///
/// # Errors
///
/// 404 for a type the company does not have; a form error for a name or
/// alias already taken; or the database's error.
pub async fn update(
    company: Ulid,
    actor: i64,
    id: Ulid,
    settings: &Settings,
) -> laravel::Result<()> {
    let (aliases, statuses) = (json!(settings.aliases), json!(settings.issue_statuses));
    let days = json!(settings.remind_days);
    tenancy::within(company, async |tx| {
        let old = one(tx, id).await?.settings();
        if old == *settings {
            return Ok(());
        }
        refuse_clashes(tx, Some(id), settings).await?;
        db::query!(
            tx,
            "UPDATE document_types
             SET name = {settings.name}, aliases = ARRAY(SELECT jsonb_array_elements_text({aliases}::jsonb)),
                 default_file_as = {settings.default_file_as},
                 default_sensitivity = {settings.default_sensitivity},
                 issue_statuses = ARRAY(SELECT jsonb_array_elements_text({statuses}::jsonb)),
                 usually_on_paper = {settings.usually_on_paper},
                 usually_expires = {settings.usually_expires},
                 remind_days = ARRAY(SELECT days::int FROM jsonb_array_elements_text({days}::jsonb) days),
                 updated_at = now()
             WHERE id = {id}"
        )
        .update()
        .await?;
        let event = Event::DocumentTypeChanged {
            document_type: id,
            old: &old,
            new: settings,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
    .map_err(translate)
}

/// Retire a type, so it is no longer offered for filing, or restore it.
/// Documents that have it keep it.
///
/// # Errors
///
/// 404 for a type the company does not have; or the database's error.
pub async fn set_retired(
    company: Ulid,
    actor: i64,
    id: Ulid,
    retired: bool,
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        let document_type = one(tx, id).await?;
        if document_type.retired == retired {
            return Ok(());
        }
        db::query!(
            tx,
            "UPDATE document_types
             SET retired_at = CASE WHEN {retired} THEN now() END, updated_at = now()
             WHERE id = {id}"
        )
        .update()
        .await?;
        let event = Event::DocumentTypeRetired {
            document_type: id,
            name: &document_type.name,
            retired,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// Delete a type no Document has, with its fields. A preset is never
/// deleted.
///
/// # Errors
///
/// 404 for a type the company does not have; a form error under
/// `document_type` for a preset or a type in use; or the database's error.
pub async fn delete(company: Ulid, actor: i64, id: Ulid) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        let document_type = one(tx, id).await?;
        if document_type.preset_key.is_some() {
            invalid!(document_type => PRESET_KEPT);
        }
        remove(tx, company, actor, id, &document_type.name).await
    })
    .await
    .map_err(translate)
}

/// Delete a type, in a transaction of whoever calls this.
///
/// # Errors
///
/// Returns the database's error, also for a type in use.
pub(crate) async fn remove(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    id: Ulid,
    name: &str,
) -> laravel::Result<()> {
    let event = Event::DocumentTypeDeleted {
        document_type: id,
        name,
    };
    activity::record(tx, company, Some(actor), &event).await?;
    db::query!(tx, "DELETE FROM document_types WHERE id = {id}")
        .delete()
        .await?;
    Ok(())
}

/// Add a field to a type, after its other fields.
///
/// # Errors
///
/// 404 for a type the company does not have; a form error for a label the
/// type already has, or past the limit of 40 fields; or the database's
/// error.
pub async fn add_field(
    company: Ulid,
    actor: i64,
    document_type: Ulid,
    kind: Kind,
    settings: &FieldSettings,
) -> laravel::Result<Ulid> {
    tenancy::within(company, async |tx| {
        one(tx, document_type).await?;
        insert_field(tx, company, actor, document_type, kind, settings).await
    })
    .await
    .map_err(translate)
}

/// Add a field, in a transaction of whoever calls this and has the type.
///
/// # Errors
///
/// Returns the database's error, also for a label that is taken.
pub(crate) async fn insert_field(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    document_type: Ulid,
    kind: Kind,
    settings: &FieldSettings,
) -> laravel::Result<Ulid> {
    let id = str::ulid();
    let FieldSettings { label, options } = settings;
    let (kind_name, options) = (kind.name(), json!(options));
    db::query!(
        tx,
        "INSERT INTO document_type_fields (company_id, id, type_id, label, kind, options, position)
         VALUES ({company}, {id}, {document_type}, {label}, {kind_name},
                 ARRAY(SELECT jsonb_array_elements_text({options}::jsonb)),
                 (SELECT coalesce(max(position) + 1, 0) FROM document_type_fields
                  WHERE type_id = {document_type}))"
    )
    .insert()
    .await?;
    let event = Event::TypeFieldAdded {
        document_type,
        field: id,
        kind,
        settings,
    };
    activity::record(tx, company, Some(actor), &event).await?;
    Ok(id)
}

/// Change a field's label, or a choice's options. Its kind never changes;
/// an option taken out stays on the Documents that have it.
///
/// # Errors
///
/// 404 for a type or field the company does not have; a form error for a
/// label the type already has; or the database's error.
pub async fn update_field(
    company: Ulid,
    actor: i64,
    document_type: Ulid,
    field: Ulid,
    label: &str,
    options: &[String],
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        let found = one(tx, document_type).await?;
        let found = field_of(&found, field)?;
        let new = field_settings(label, found.kind, options)?;
        let old = found.settings();
        if old == new {
            return Ok(());
        }
        let (label, options) = (&new.label, json!(new.options));
        db::query!(
            tx,
            "UPDATE document_type_fields
             SET label = {label}, options = ARRAY(SELECT jsonb_array_elements_text({options}::jsonb)),
                 updated_at = now()
             WHERE id = {field} AND type_id = {document_type}"
        )
        .update()
        .await?;
        let event = Event::TypeFieldChanged {
            document_type,
            field,
            old: &old,
            new: &new,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
    .map_err(translate)
}

/// Retire a field, so filing no longer asks for it, or restore it.
/// Documents keep the values they have.
///
/// # Errors
///
/// 404 for a type or field the company does not have; or the database's
/// error.
pub async fn set_field_retired(
    company: Ulid,
    actor: i64,
    document_type: Ulid,
    field: Ulid,
    retired: bool,
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        let found = one(tx, document_type).await?;
        let found = field_of(&found, field)?;
        if found.retired == retired {
            return Ok(());
        }
        db::query!(
            tx,
            "UPDATE document_type_fields
             SET retired_at = CASE WHEN {retired} THEN now() END, updated_at = now()
             WHERE id = {field} AND type_id = {document_type}"
        )
        .update()
        .await?;
        let event = Event::TypeFieldRetired {
            document_type,
            field,
            label: &found.label,
            retired,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// Delete a field no Document has a value for. A preset's field is never
/// deleted.
///
/// # Errors
///
/// 404 for a type or field the company does not have; a form error under
/// `field` for a preset's field or one in use; or the database's error.
pub async fn delete_field(
    company: Ulid,
    actor: i64,
    document_type: Ulid,
    field: Ulid,
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        let found = one(tx, document_type).await?;
        let found = field_of(&found, field)?;
        if found.preset_key.is_some() {
            invalid!(field => PRESET_FIELD_KEPT);
        }
        let event = Event::TypeFieldDeleted {
            document_type,
            field,
            label: &found.label,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        db::query!(
            tx,
            "DELETE FROM document_type_fields WHERE id = {field} AND type_id = {document_type}"
        )
        .delete()
        .await?;
        Ok(())
    })
    .await
    .map_err(translate)
}

/// Put a type's fields in `order`, which names each of its fields once,
/// retired ones included.
///
/// # Errors
///
/// 404 for a type the company does not have; a form error under `fields`
/// when `order` is not exactly its fields; or the database's error.
pub async fn reorder_fields(
    company: Ulid,
    actor: i64,
    document_type: Ulid,
    order: &[Ulid],
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        let found = one(tx, document_type).await?;
        let old: Vec<Ulid> = found.fields.iter().map(|f| f.id).collect();
        if old == order {
            return Ok(());
        }
        let (mut sorted_old, mut sorted_new) = (old.clone(), order.to_vec());
        sorted_old.sort_unstable();
        sorted_new.sort_unstable();
        if sorted_old != sorted_new {
            invalid!(fields => ORDER_STALE);
        }
        let ids = json!(order);
        db::query!(
            tx,
            "UPDATE document_type_fields f
             SET position = o.place - 1, updated_at = now()
             FROM jsonb_array_elements_text({ids}::jsonb) WITH ORDINALITY AS o(id, place)
             WHERE f.id = o.id AND f.type_id = {document_type}"
        )
        .update()
        .await?;
        let label = |id: &Ulid| {
            found
                .fields
                .iter()
                .find(|f| f.id == *id)
                .map(|f| f.label.clone())
                .unwrap_or_default()
        };
        let event = Event::TypeFieldsReordered {
            document_type,
            old: old.iter().map(label).collect(),
            new: order.iter().map(label).collect(),
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}
