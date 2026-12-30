//! Facts (W14.12, W14.19, D-130, D-222, ADR 0009): what the company's
//! Documents say of a Contact or a Project, such as "Monthly rent: PHP 55,000
//! from 1 June 2025", each with the page that says it.
//!
//! - **Two times.** A Fact was true from one day until another, as far as
//!   anyone knows; and Recordant held it as true from when it was recorded
//!   until it was closed. Its words never change: it is closed once, as
//!   ended, succeeded by another value, corrected or taken back, and what
//!   replaces it is a Fact of its own. The database holds all of this.
//! - **Who reads one** follows the Folders ([`access::Gate::facts`]): whoever
//!   can open one of its sources, and only those sources are named. Nothing
//!   says that there are others, so a value that is in the way of one the
//!   person cannot read is let through and stands beside it.
//! - **Who records one** has Contribute on the Document that says it, whose
//!   Official Version is the source (D-038). To close one takes Contribute
//!   on a Document it rests on.
//! - **What is held no more**, and what was held on a past day, is for admins
//!   and whoever has `export` (PD-03): it shows what was corrected since.
//! - When the last source of a Fact is deleted for good, the Fact loses its
//!   words and keeps its dates (F14.26). An admin can erase one that names a
//!   person ([`erase`], W11.4).

use std::collections::BTreeMap;

use laravel::db::{self, Transaction};
use laravel::prelude::*;
use laravel::str::{self, Ulid};
use laravel::time::civil::Date;
use laravel::validation::{InvalidInput, invalid};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use crate::access::{self, FactRow, Gate, Level, Whose};
use crate::activity::{self, Event, Reader};
use crate::details::{self, Amount};
use crate::document_types;
use crate::forms::{self, blank, filled, line};
use crate::holds::{self, Erased};
use crate::ledger::{self, Item};
use crate::links::To;
use crate::reading;
use crate::reentry::Reentered;
use crate::trash::Category;
use crate::usual_facts::{self, Usual};
use crate::{abilities, exports, fact_proposals, merges, tenancy};

/// The most Facts one page shows.
pub const MOST: usize = 1000;
/// The last page a source can name when nobody knows how many there are.
const LAST_PAGE: i32 = 100_000;

pub const CHOOSE: &str = "Choose one from the list.";
pub const NOT_OFFICIAL: &str =
    "A Fact comes from an Official Version. Mark one of this Document Official first.";
pub const SAID_ALREADY: &str = "This page is a source of this Fact already.";
pub const NOT_YOURS: &str =
    "You can’t change what it says already, so choose that both are true, or ask someone who can.";
pub const ONE_AT_A_TIME: &str =
    "It says more than one thing for these days. Correct those one at a time.";
pub const FROM_WHICH_DAY: &str = "Say from which day the new value is true.";

/// What a Fact says: exactly one of these.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Value {
    Text {
        value: String,
    },
    Date {
        value: Date,
    },
    Amount {
        /// With two decimals, no separators.
        value: String,
        currency: String,
    },
    Number {
        /// Without needless zeros or separators.
        value: String,
        unit: Option<String>,
    },
}

/// Which of them, as a form says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Text,
    Date,
    Amount,
    Number,
}

impl Kind {
    const ALL: [Self; 4] = [Self::Text, Self::Date, Self::Amount, Self::Number];

    /// As the database has it.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Date => "date",
            Self::Amount => "amount",
            Self::Number => "number",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// As the Activity log says it.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Date => "Date",
            Self::Amount => "Amount",
            Self::Number => "Number",
        }
    }
}

impl Value {
    const fn kind(&self) -> &'static str {
        match self {
            Self::Text { .. } => "text",
            Self::Date { .. } => "date",
            Self::Amount { .. } => "amount",
            Self::Number { .. } => "number",
        }
    }

    /// As an entry of the Activity log keeps it.
    pub(crate) fn logged(&self) -> Json {
        match self {
            Self::Text { value } => json!(value),
            Self::Date { value } => json!(value),
            Self::Amount { value, currency } => json!({ "amount": value, "currency": currency }),
            Self::Number { value, unit } => json!(with_unit(value, unit.as_deref())),
        }
    }

    fn of(row: &FactRow) -> laravel::Result<Self> {
        let value = row.value.clone();
        Ok(match row.kind.as_str() {
            "text" => Self::Text { value },
            "date" => Self::Date {
                value: value.parse()?,
            },
            "amount" => Self::Amount {
                value,
                currency: row.currency.clone().unwrap_or_default(),
            },
            "number" => Self::Number {
                value,
                unit: row.unit.clone(),
            },
            other => {
                return Err(laravel::Error::msg(format!(
                    "unknown kind of Fact {other:?}"
                )));
            }
        })
    }

    /// In words, for a sentence: "PHP 55,000.00".
    fn words(&self) -> String {
        match self {
            Self::Text { value } => value.clone(),
            Self::Date { value } => in_words(*value),
            Self::Amount { value, currency } => format!("{currency} {}", grouped(value)),
            Self::Number { value, unit } => with_unit(&grouped(value), unit.as_deref()),
        }
    }
}

fn with_unit(number: &str, unit: Option<&str>) -> String {
    unit.map_or_else(|| number.to_owned(), |unit| format!("{number} {unit}"))
}

fn grouped(number: &str) -> String {
    let (sign, digits) = number
        .strip_prefix('-')
        .map_or(("", number), |digits| ("-", digits));
    let (whole, places) = digits
        .split_once('.')
        .map_or((digits, String::new()), |(whole, places)| {
            (whole, format!(".{places}"))
        });
    format!("{sign}{}{places}", crate::activity_words::thousands(whole))
}

fn in_words(day: Date) -> String {
    day.strftime("%b %-d, %Y").to_string()
}

/// What is said of a Contact or a Project, and of which days.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    pub name: String,
    #[serde(flatten)]
    pub value: Value,
    /// The first and the last day it is true, as far as anyone knows.
    pub from: Option<Date>,
    pub until: Option<Date>,
}

impl Said {
    fn of(row: &FactRow) -> laravel::Result<Self> {
        Ok(Self {
            name: row.name.clone(),
            value: Value::of(row)?,
            from: row.valid_from,
            until: row.valid_until,
        })
    }

    /// Whether some day is in both.
    pub(crate) fn overlaps(&self, other: &Self) -> bool {
        let before = |until: Option<Date>, from: Option<Date>| {
            until.zip(from).is_some_and(|(until, from)| until < from)
        };
        !before(self.until, other.from) && !before(other.until, self.from)
    }

    fn true_on(&self, day: Date) -> bool {
        self.from.is_none_or(|from| from <= day) && self.until.is_none_or(|until| until >= day)
    }

    /// "PHP 50,000.00 from Jun 1, 2024 until May 31, 2025".
    pub(crate) fn words(&self) -> String {
        let mut words = self.value.words();
        if let Some(from) = self.from {
            words = format!("{words} from {}", in_words(from));
        }
        if let Some(until) = self.until {
            words = format!("{words} until {}", in_words(until));
        }
        words
    }
}

/// What was done to a Fact, as the Activity log says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Did {
    Recorded,
    /// Another page says the same.
    Restated,
    Ended,
    Corrected,
    Retracted,
}

/// A page that says it, of a Version the reader can open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub document: Ulid,
    pub title: String,
    pub number: i32,
    pub page: i32,
    pub official: bool,
    /// Its key, which nobody with View is told (D-158).
    #[serde(skip_serializing)]
    version: Ulid,
    /// The reader has Contribute there.
    #[serde(skip_serializing)]
    changes: bool,
}

/// The Contact or Project a Fact is about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct About {
    pub to: To,
    pub id: Ulid,
    pub name: String,
    pub deleted: bool,
}

/// A Fact, for one reader.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Fact {
    pub id: Ulid,
    pub about: About,
    #[serde(flatten)]
    pub said: Said,
    pub sources: Vec<Source>,
    /// One of those sources is still Official. When none is, someone should
    /// look at it again (F14.25).
    pub stands: bool,
    pub recorded_by: String,
    pub recorded_at: String,
    /// When it was held no more, and as what: `ended`, `succeeded`,
    /// `corrected` or `retracted`.
    pub held_until: Option<String>,
    pub closed_as: Option<String>,
    pub can_change: bool,
    #[serde(skip)]
    beside_others: bool,
    /// The one it was recorded of. What changes it stays with that one, so
    /// that undoing a merge gives both back their own (W14.13, D-225).
    #[serde(skip)]
    own: (To, Ulid),
}

impl Fact {
    /// What it is about, as whoever merged two has it.
    #[must_use]
    pub const fn is_about(&self) -> (To, Ulid) {
        (self.about.to, self.about.id)
    }

    fn of(row: &FactRow) -> laravel::Result<Self> {
        let to = if row.to == "contact" {
            To::Contact
        } else {
            To::Project
        };
        Ok(Self {
            id: row.id,
            own: (to, row.own_id),
            about: About {
                to,
                id: row.record_id,
                name: row.record.clone(),
                deleted: row.record_deleted,
            },
            said: Said::of(row)?,
            sources: serde_json::from_str(&row.sources)?,
            stands: row.stands,
            recorded_by: row.recorded_by.clone(),
            recorded_at: row.recorded_at.clone(),
            held_until: row.held_until.clone(),
            closed_as: row.closed_as.clone(),
            can_change: row.level_rank >= Level::Contribute.rank() && row.held_until.is_none(),
            beside_others: row.beside_others,
        })
    }
}

fn facts(rows: &[FactRow]) -> laravel::Result<Vec<Fact>> {
    rows.iter().map(Fact::of).collect()
}

/// One more than a page shows says whether there are more.
const ONE_MORE: i64 = 1001;

/// A Document's page shows as many of them.
const ON_A_DOCUMENT: i64 = 1000;

/// The Facts a Document says, and what a new one can come from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OnDocument {
    pub facts: Vec<Fact>,
    /// The Official Version, from Contribute.
    pub source: Option<Official>,
    /// What its type usually says (W14.13), for whoever can record it.
    pub usual: Vec<Usual>,
}

/// The Version a new Fact comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Official {
    #[serde(skip)]
    id: Ulid,
    pub number: i32,
    /// None while nobody has counted them.
    pub pages: Option<i32>,
}

async fn official(tx: &mut Transaction<'_>, document: Ulid) -> laravel::Result<Option<Official>> {
    let found = db::query!(
        tx,
        "SELECT v.id, v.number
         FROM version_states s
         JOIN versions v ON v.company_id = s.company_id AND v.id = s.version_id
         WHERE s.document_id = {document} AND s.state = 'official' AND s.trashed_at IS NULL"
    )
    .select_one_as::<(Ulid, i32)>()
    .await?;
    let Some((id, number)) = found else {
        return Ok(None);
    };
    let pages = reading::page_count(tx, id).await?;
    Ok(Some(Official { id, number, pages }))
}

/// The Facts of `document` for its page. Check that the person can open it
/// first, and give their `level`.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn of_document(
    tx: &mut Transaction<'_>,
    gate: &Gate,
    document: Ulid,
    level: Level,
) -> laravel::Result<OnDocument> {
    let rows = gate
        .facts(tx, Whose::Document(document), None, false, ON_A_DOCUMENT)
        .await?;
    let source = if level >= Level::Contribute {
        official(tx, document).await?
    } else {
        None
    };
    Ok(OnDocument {
        facts: facts(&rows)?,
        usual: if source.is_some() {
            usual_facts::of_document(tx, gate, document).await?
        } else {
            Vec::new()
        },
        source,
    })
}

/// The Facts of one name about a Contact or a Project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Named {
    pub name: String,
    /// What was true on the day asked for.
    pub then: Vec<Fact>,
    /// What was true on other days, and what is held no more.
    pub others: Vec<Fact>,
}

/// What a page about a Contact's or a Project's Facts shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OfRecord {
    pub facts: Vec<Named>,
    /// There are more than one page shows.
    pub more: bool,
}

/// Which day someone asks about.
#[derive(Clone, Copy, Debug)]
pub struct Asked {
    /// What was true on this day.
    pub on: Date,
    /// As Recordant held it at the end of this day; as it holds it now, when
    /// none.
    pub known: Option<Date>,
}

/// The Facts about `record` that the person of `gate` can read, by name.
/// What is held no more is there with `looks_back` alone ([`may_look_back`]).
///
/// # Errors
///
/// Returns the database's error.
pub async fn of_record(
    tx: &mut Transaction<'_>,
    gate: &Gate,
    (to, record): (To, Ulid),
    asked: Asked,
    looks_back: bool,
) -> laravel::Result<OfRecord> {
    let rows = gate
        .facts(
            tx,
            Whose::Record(to, record),
            asked.known,
            looks_back,
            ONE_MORE,
        )
        .await?;
    let more = rows.len() > MOST;
    let mut named: BTreeMap<String, Named> = BTreeMap::new();
    for fact in facts(rows.get(..MOST).unwrap_or(&rows))? {
        let one = named
            .entry(fact.said.name.to_lowercase())
            .or_insert_with(|| Named {
                name: fact.said.name.clone(),
                then: Vec::new(),
                others: Vec::new(),
            });
        if fact.held_until.is_none() && fact.said.true_on(asked.on) {
            one.then.push(fact);
        } else {
            one.others.push(fact);
        }
    }
    Ok(OfRecord {
        facts: named.into_values().collect(),
        more,
    })
}

/// Whether someone may see what was corrected since (PD-03).
#[must_use]
pub const fn may_look_back(abilities: abilities::Abilities) -> bool {
    abilities.has(abilities::Ability::Admin) || abilities.has(abilities::Ability::Export)
}

/// What becomes of what is said already for some of the same days.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Earlier {
    /// It was true until the day before the new one.
    Changed,
    /// It never was.
    Wrong,
    /// Both are true.
    Beside,
}

/// A Fact as typed. Dates are the first and the last day.
#[laravel::input]
#[validate(authenticated)]
#[derive(Clone)]
pub struct Typed {
    pub to: To,
    #[serde(default)]
    #[validate(max_length(200))]
    pub id: Option<String>,
    #[serde(default)]
    #[validate(max_length(300))]
    pub name: Option<String>,
    pub kind: Kind,
    #[serde(default)]
    #[validate(max_length(2000))]
    pub value: Option<String>,
    #[serde(default)]
    #[validate(max_length(3))]
    pub currency: Option<String>,
    #[serde(default)]
    #[validate(max_length(100))]
    pub unit: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    pub from: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    pub until: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    pub page: Option<String>,
    /// Only once the person was told what it says already.
    #[serde(default)]
    pub earlier: Option<Earlier>,
    /// The one of what AI proposes that this is, whatever the person changed
    /// in it (W14.15, D-263).
    #[serde(default)]
    #[validate(max_length(26))]
    pub proposal: Option<String>,
}

impl Typed {
    /// What was typed, and the page, or a message for each part that does
    /// not fit.
    fn read(&self, source: &Official) -> laravel::Result<(Said, i32)> {
        let mut errors = InvalidInput::new();
        let mut wrong = |field: &str, message: &str| {
            errors.add(field.to_owned(), message.to_owned());
        };
        let name = line("name", self.name.as_deref(), 100, &mut wrong);
        if blank(self.name.as_deref()) {
            wrong("name", "Enter what it is, such as Monthly rent.");
        }
        let value = self.value(&mut wrong);
        let from = forms::day("from", "first day", self.from.as_deref(), &mut wrong);
        let until = forms::day("until", "last day", self.until.as_deref(), &mut wrong);
        if from.zip(until).is_some_and(|(from, until)| until < from) {
            wrong("until", "The last day is before the first.");
        }
        let last = source.pages.unwrap_or(LAST_PAGE).max(1);
        let page = filled(self.page.as_deref()).map_or(Some(1), |page| {
            page.parse().ok().filter(|page| (1..=last).contains(page))
        });
        if page.is_none() {
            wrong(
                "page",
                &match source.pages {
                    Some(_) => format!("Enter a page from 1 to {last}."),
                    None => "Enter the number of a page.".to_owned(),
                },
            );
        }
        match (name, value, page) {
            (Some(name), Some(value), Some(page)) if errors.is_empty() => Ok((
                Said {
                    name,
                    value,
                    from,
                    until,
                },
                page,
            )),
            _ => Err(errors.into()),
        }
    }

    fn value(&self, wrong: &mut impl FnMut(&str, &str)) -> Option<Value> {
        let typed = self.value.as_deref();
        if blank(typed) {
            wrong("value", "Enter what the Document says.");
            return None;
        }
        match self.kind {
            Kind::Text => line("value", typed, 500, wrong).map(|value| Value::Text { value }),
            Kind::Date => {
                forms::day("value", "date", typed, wrong).map(|value| Value::Date { value })
            }
            Kind::Amount => {
                let currency = filled(self.currency.as_deref()).unwrap_or("PHP");
                match details::amount(filled(typed)?, currency) {
                    Ok(Amount { amount, currency }) => Some(Value::Amount {
                        value: amount,
                        currency,
                    }),
                    Err((field, message)) => {
                        wrong(if field == "amount" { "value" } else { field }, message);
                        None
                    }
                }
            }
            Kind::Number => {
                let unit = line("unit", self.unit.as_deref(), 30, wrong);
                let Some(value) = document_types::decimal(filled(typed)?, 6) else {
                    wrong("value", "Enter a number, such as 1,234.5.");
                    return None;
                };
                Some(Value::Number {
                    value: plain(&value),
                    unit,
                })
            }
        }
    }
}

/// One way to write each number: 120.5 for 0120.50.
pub(crate) fn plain(number: &str) -> String {
    let (sign, digits) = number
        .strip_prefix('-')
        .map_or(("", number), |digits| ("-", digits));
    let (whole, places) = digits.split_once('.').unwrap_or((digits, ""));
    let (whole, places) = (whole.trim_start_matches('0'), places.trim_end_matches('0'));
    let whole = if whole.is_empty() { "0" } else { whole };
    match (whole, places) {
        ("0", "") => "0".to_owned(),
        (whole, "") => format!("{sign}{whole}"),
        (whole, places) => format!("{sign}{whole}.{places}"),
    }
}

/// Changes to what is said of one Contact or Project take turns, so that two
/// people never record two values for the same days unawares.
async fn take_turns(tx: &mut Transaction<'_>, record: Ulid) -> laravel::Result<()> {
    let turn = format!("the Facts of {record}");
    db::query!(
        tx,
        "SELECT pg_advisory_xact_lock(hashtextextended({turn}, 0))"
    )
    .statement()
    .await?;
    Ok(())
}

/// Whether the Fact still has its words, held so that they do not go with
/// another of its sources while it gets one more.
async fn still_said(tx: &mut Transaction<'_>, id: Ulid) -> laravel::Result<bool> {
    let gone: Option<bool> = db::query!(
        tx,
        "SELECT emptied_at IS NOT NULL FROM facts WHERE id = {id} FOR NO KEY UPDATE"
    )
    .scalar()
    .await?;
    Ok(gone == Some(false))
}

/// The Contact or Project typed, held so that it is not deleted meanwhile;
/// none for one that is deleted or none of the company's.
async fn chosen(tx: &mut Transaction<'_>, typed: &Typed) -> laravel::Result<Option<Ulid>> {
    let Some(id) = typed
        .id
        .as_deref()
        .and_then(|id| id.trim().parse::<Ulid>().ok())
    else {
        return Ok(None);
    };
    // It may have been merged since it was chosen (D-225).
    let id = merges::standing(tx, (typed.to, id)).await?;
    let found = match typed.to {
        To::Contact => db::query!(
            tx,
            "SELECT id FROM contacts WHERE id = {id} AND deleted_at IS NULL FOR SHARE"
        ),
        To::Project => db::query!(
            tx,
            "SELECT id FROM projects WHERE id = {id} AND deleted_at IS NULL FOR SHARE"
        ),
    };
    Ok((!found.select().await?.is_empty()).then_some(id))
}

/// Who changes what is said of which Contact or Project.
#[derive(Clone, Copy)]
struct Doing {
    company: Ulid,
    actor: i64,
    about: (To, Ulid),
    /// AI proposed what they record (W14.15).
    proposed: bool,
}

/// Where a new Fact comes from.
#[derive(Clone, Copy)]
enum From {
    /// A page of this Version.
    Page(Ulid, i32),
    /// The same pages as this Fact, whether or not the person can open all.
    Fact(Ulid),
}

impl Doing {
    /// The same about the one that the first of `earlier` was recorded of:
    /// of two that were merged, either may have it.
    fn after(self, earlier: &[&Fact]) -> Self {
        Self {
            about: earlier.first().map_or(self.about, |first| first.own),
            ..self
        }
    }

    /// Add `said` as a Fact of its own. It stands beside others when
    /// `beside` says so, or when a value the person cannot read is in its
    /// way: they are never told of it (D-056).
    async fn add(
        self,
        tx: &mut Transaction<'_>,
        said: &Said,
        from: From,
        beside: bool,
        instead: &[Ulid],
    ) -> laravel::Result<Ulid> {
        let Self {
            company,
            actor,
            about: (to, record),
            ..
        } = self;
        let (contact, project) = to.either(record);
        let id = str::ulid();
        let (first, next) = (said.from, said.until.map(Date::tomorrow).transpose()?);
        let closing = activity::listed(instead);
        let (name, kind) = (&said.name, said.value.kind());
        let in_the_way: Option<bool> = db::query!(
            tx,
            "SELECT EXISTS (
                 SELECT 1 FROM facts f
                 WHERE coalesce(f.contact_id, f.project_id) = {record} AND lower(f.name) = lower({name})
                   AND f.held_until IS NULL AND f.emptied_at IS NULL AND NOT f.beside_others
                   AND f.id <> ALL (string_to_array({closing}, ','))
                   AND daterange(f.valid_from, f.valid_to) && daterange({first}, {next}))"
        )
        .scalar()
        .await?;
        let beside = beside || in_the_way == Some(true);
        let (mut text, mut date, mut amount, mut currency, mut number, mut unit) =
            (None, None, None, None, None, None);
        match &said.value {
            Value::Text { value } => text = Some(value.as_str()),
            Value::Date { value } => date = Some(*value),
            Value::Amount {
                value,
                currency: of,
            } => {
                (amount, currency) = (Some(value.as_str()), Some(of.as_str()));
            }
            Value::Number { value, unit: of } => {
                (number, unit) = (Some(value.as_str()), of.as_deref());
            }
        }
        let (version, page) = match from {
            From::Page(version, page) => (version, page),
            From::Fact(before) => {
                let row = db::query!(
                    tx,
                    "SELECT source_version_id, source_page FROM facts WHERE id = {before}"
                )
                .select_one_as::<(Ulid, i32)>()
                .await?;
                row.ok_or_else(|| laravel::Error::msg("a Fact without its source"))?
            }
        };
        db::query!(
            tx,
            "INSERT INTO facts (company_id, id, contact_id, project_id, name, kind, text_value, date_value,
                                amount_value, currency, number_value, unit, valid_from, valid_to, beside_others,
                                recorded_by, source_version_id, source_page)
             VALUES ({company}, {id}, {contact}, {project}, {name}, {kind}, {text}, {date},
                     {amount}::text::numeric, {currency}, {number}::text::numeric, {unit}, {first}, {next}, {beside},
                     {actor}, {version}, {page})"
        )
        .insert()
        .await?;
        match from {
            From::Page(..) => {
                db::query!(
                    tx,
                    "INSERT INTO fact_sources (company_id, fact_id, version_id, page, added_by)
                     VALUES ({company}, {id}, {version}, {page}, {actor})"
                )
                .insert()
                .await?;
            }
            From::Fact(before) => {
                db::query!(
                    tx,
                    "INSERT INTO fact_sources (company_id, fact_id, version_id, page, added_by)
                     SELECT s.company_id, {id}, s.version_id, s.page, {actor} FROM fact_sources s
                     WHERE s.fact_id = {before}"
                )
                .insert()
                .await?;
            }
        }
        Ok(id)
    }

    /// Close `fact`, which `by` replaces.
    async fn close(
        self,
        tx: &mut Transaction<'_>,
        fact: Ulid,
        closed_as: &str,
        by: Option<Ulid>,
    ) -> laravel::Result<()> {
        let actor = self.actor;
        db::query!(
            tx,
            "UPDATE facts SET held_until = now(), closed_as = {closed_as}, closed_by = {actor}, replaced_by = {by}
             WHERE id = {fact}"
        )
        .update()
        .await?;
        Ok(())
    }

    /// End `fact` with `last` as its last day: it is closed, and one that
    /// says the same until then takes its place.
    async fn end(
        self,
        tx: &mut Transaction<'_>,
        fact: &Fact,
        last: Date,
        closed_as: &str,
    ) -> laravel::Result<()> {
        let mut said = fact.said.clone();
        said.until = Some(last);
        let beside = fact.beside_others;
        let now = self
            .add(tx, &said, From::Fact(fact.id), beside, &[fact.id])
            .await?;
        self.close(tx, fact.id, closed_as, Some(now)).await?;
        self.log_change(tx, Did::Ended, fact, (now, &said)).await
    }

    /// The entry of a change to `fact` stands with a Document that says it
    /// and that the person can change, so that whoever reads the entry can
    /// read the Fact.
    async fn log_change(
        self,
        tx: &mut Transaction<'_>,
        did: Did,
        fact: &Fact,
        (id, said): (Ulid, &Said),
    ) -> laravel::Result<()> {
        let Some(source) = fact.sources.iter().find(|source| source.changes) else {
            laravel::abort!(403, Level::Contribute.refusal())
        };
        let at = (source.version, source.number, source.page);
        self.log(tx, did, (id, said), at).await
    }

    async fn log(
        self,
        tx: &mut Transaction<'_>,
        did: Did,
        (fact, said): (Ulid, &Said),
        (version, number, page): (Ulid, i32, i32),
    ) -> laravel::Result<()> {
        let (to, other) = self.about;
        let event = Event::VersionFact {
            version,
            number,
            did,
            fact,
            to,
            other,
            said,
            page: Some(page),
            proposed: self.proposed && matches!(did, Did::Recorded | Did::Restated),
        };
        activity::record(tx, self.company, Some(self.actor), &event).await
    }
}

/// While a Fact and what replaces it are both there, two values stand for
/// the same days; the database looks once both are written.
async fn replacing(tx: &mut Transaction<'_>, done: bool) -> laravel::Result<()> {
    let query = if done {
        db::query!(tx, "SET CONSTRAINTS facts_one_value_at_a_time IMMEDIATE")
    } else {
        db::query!(tx, "SET CONSTRAINTS facts_one_value_at_a_time DEFERRED")
    };
    query.statement().await?;
    Ok(())
}

/// Every Fact held about `record` that the person can read.
async fn held(
    tx: &mut Transaction<'_>,
    gate: &Gate,
    (to, record): (To, Ulid),
) -> laravel::Result<Vec<Fact>> {
    let rows = gate
        .facts(tx, Whose::Record(to, record), None, false, i64::MAX)
        .await?;
    facts(&rows)
}

/// What each of `earlier` says, for the message that asks what became of it.
fn says_already(earlier: &[&Fact]) -> String {
    let says: Vec<String> = earlier.iter().map(|fact| fact.said.words()).collect();
    format!("It says already: {}.", says.join("; "))
}

/// Whether the type of `document` says that several of `name` may be true at
/// once (W14.13, D-224).
async fn several_at_once(
    tx: &mut Transaction<'_>,
    gate: &Gate,
    document: Ulid,
    name: &str,
) -> laravel::Result<bool> {
    let usual = usual_facts::of_document(tx, gate, document).await?;
    Ok(usual
        .iter()
        .any(|usual| usual.several && usual.name.to_lowercase() == name.to_lowercase()))
}

/// Record what a page of the Official Version of `document` says. Said
/// already in the very same words, the page becomes one more source. When
/// another value stands for some of the same days, the person says what
/// became of it ([`Earlier`]) before anything is recorded. Gives what was
/// done.
///
/// # Errors
///
/// Returns 404 when the person cannot open the Document, 403 when they have
/// less than Contribute on its Folder, a form error for what does not fit, or
/// the database's error.
pub async fn record(
    company: Ulid,
    actor: i64,
    document: Ulid,
    typed: &Typed,
) -> laravel::Result<Did> {
    access::within(company, actor, async |tx, gate| {
        gate.document(tx, document, Level::Contribute).await?;
        let Some(source) = official(tx, document).await? else {
            invalid!(page => NOT_OFFICIAL);
        };
        let proposal = match typed.proposal.as_deref() {
            None => None,
            Some(id) => Some(fact_proposals::hold(tx, source.id, id).await?),
        };
        let (did, fact) = put(tx, gate, (company, actor), document, (typed, &source)).await?;
        if let Some(proposal) = proposal {
            proposal.recorded(tx, actor, fact).await?;
        }
        Ok(did)
    })
    .await
}

/// [`record`], once the person may. Gives the Fact that says it now, too.
async fn put(
    tx: &mut Transaction<'_>,
    gate: &Gate,
    (company, actor): (Ulid, i64),
    document: Ulid,
    (typed, source): (&Typed, &Official),
) -> laravel::Result<(Did, Ulid)> {
    let (said, page) = typed.read(source)?;
    let Some(record) = chosen(tx, typed).await? else {
        invalid!(id => CHOOSE);
    };
    take_turns(tx, record).await?;
    let doing = Doing {
        company,
        actor,
        about: (typed.to, record),
        proposed: typed.proposal.is_some(),
    };
    let at = (source.id, source.number, page);
    let all = held(tx, gate, doing.about).await?;
    let of_the_name: Vec<&Fact> = all
        .iter()
        .filter(|fact| fact.said.name.to_lowercase() == said.name.to_lowercase())
        .collect();

    let same = |fact: &&&Fact| {
        fact.said.value == said.value
            && (fact.said.from, fact.said.until) == (said.from, said.until)
    };
    if let Some(fact) = of_the_name.iter().find(same)
        && still_said(tx, fact.id).await?
    {
        let added = db::query!(
            tx,
            "INSERT INTO fact_sources (company_id, fact_id, version_id, page, added_by)
             VALUES ({company}, {fact.id}, {source.id}, {page}, {actor}) ON CONFLICT DO NOTHING"
        )
        .update()
        .await?;
        if added == 0 {
            invalid!(name => SAID_ALREADY);
        }
        doing.log(tx, Did::Restated, (fact.id, &said), at).await?;
        return Ok((Did::Restated, fact.id));
    }

    let earlier: Vec<&Fact> = of_the_name
        .into_iter()
        .filter(|fact| fact.said.overlaps(&said))
        .collect();
    let answer = match typed.earlier {
        _ if earlier.is_empty() => Earlier::Beside,
        None if several_at_once(tx, gate, document, &said.name).await? => Earlier::Beside,
        None => invalid!(earlier => format!("{} Say what is right.", says_already(&earlier))),
        Some(answer) => answer,
    };
    if answer != Earlier::Beside && !earlier.iter().all(|fact| fact.can_change) {
        invalid!(earlier => NOT_YOURS);
    }
    replacing(tx, false).await?;
    let now = match answer {
        Earlier::Beside => {
            let id = doing
                .add(
                    tx,
                    &said,
                    From::Page(source.id, page),
                    !earlier.is_empty(),
                    &[],
                )
                .await?;
            doing.log(tx, Did::Recorded, (id, &said), at).await?;
            id
        }
        Earlier::Changed => {
            let Some(first) = said.from else {
                invalid!(from => FROM_WHICH_DAY);
            };
            if let Some(later) = earlier
                .iter()
                .find(|fact| fact.said.from.is_some_and(|from| from >= first))
            {
                invalid!(earlier => format!(
                    "It says {}, which does not begin before the new value. Correct that instead.",
                    later.said.words()
                ));
            }
            let last = first.yesterday()?;
            for fact in &earlier {
                let its = Doing {
                    about: fact.own,
                    ..doing
                };
                its.end(tx, fact, last, "succeeded").await?;
            }
            // It goes on with the one whose value it follows.
            let id = doing
                .after(&earlier)
                .add(tx, &said, From::Page(source.id, page), false, &[])
                .await?;
            doing.log(tx, Did::Recorded, (id, &said), at).await?;
            id
        }
        Earlier::Wrong => {
            let [wrong] = earlier.as_slice() else {
                invalid!(earlier => ONE_AT_A_TIME);
            };
            doing
                .after(&earlier)
                .correct(tx, wrong, &said, (at, false))
                .await?
        }
    };
    replacing(tx, true).await?;
    Ok((Did::Recorded, now))
}

/// The Fact `id` among those of `document`, and the turn to change it; 404
/// when the person cannot read it there.
async fn to_change(
    tx: &mut Transaction<'_>,
    gate: &mut Gate,
    document: Ulid,
    id: Ulid,
) -> laravel::Result<Fact> {
    gate.document(tx, document, Level::Contribute).await?;
    // Read again once it is ours: someone else may have been first.
    for turn in [true, false] {
        let rows = gate
            .facts(tx, Whose::Document(document), None, false, i64::MAX)
            .await?;
        let Some(fact) = facts(&rows)?.into_iter().find(|fact| fact.id == id) else {
            laravel::abort!(404)
        };
        if !turn {
            return Ok(fact);
        }
        take_turns(tx, fact.about.id).await?;
    }
    laravel::abort!(404)
}

/// Say that the Fact `id`, which `document` says, was last true on a day
/// before the one it says now, if any.
///
/// # Errors
///
/// As [`record`]; 404 for a Fact the person cannot read there, or that is
/// held no more.
pub async fn end(
    company: Ulid,
    actor: i64,
    document: Ulid,
    id: Ulid,
    last: Option<&str>,
) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        let fact = to_change(tx, gate, document, id).await?;
        let mut errors = InvalidInput::new();
        let last = forms::day("until", "last day", last, &mut |field, message| {
            errors.add(field.to_owned(), message.to_owned());
        });
        if !errors.is_empty() {
            return Err(errors.into());
        }
        let Some(last) = last else {
            invalid!(until => "Enter the last day it was true.");
        };
        if fact.said.from.is_some_and(|from| last < from) {
            invalid!(until => "The last day is before the first.");
        }
        if let Some(until) = fact.said.until.filter(|until| last >= *until) {
            invalid!(until => format!("It ends on {} already. Correct it if that is wrong.", in_words(until)));
        }
        let doing = Doing {
            company,
            actor,
            about: fact.own,
            proposed: false,
        };
        replacing(tx, false).await?;
        doing.end(tx, &fact, last, "ended").await?;
        replacing(tx, true).await
    })
    .await
}

/// Correct the Fact `id`, which `document` says, to what was typed: it was
/// never as it says.
///
/// # Errors
///
/// As [`end`].
pub async fn correct(
    company: Ulid,
    actor: i64,
    document: Ulid,
    id: Ulid,
    typed: &Typed,
) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        let fact = to_change(tx, gate, document, id).await?;
        let Some(source) = official(tx, document).await? else {
            invalid!(page => NOT_OFFICIAL);
        };
        let (said, page) = typed.read(&source)?;
        if said == fact.said {
            invalid!(value => "This is what it says already.");
        }
        let doing = Doing {
            company,
            actor,
            about: fact.own,
            proposed: false,
        };
        let all = held(tx, gate, doing.about).await?;
        let others: Vec<&Fact> = all
            .iter()
            .filter(|other| {
                other.id != fact.id
                    && other.said.name.to_lowercase() == said.name.to_lowercase()
                    && other.said.overlaps(&said)
            })
            .collect();
        // One that stood beside others may go on doing so.
        if !fact.beside_others && !others.iter().all(|other| other.beside_others) {
            invalid!(value => format!("{} Correct or end that first.", says_already(&others)));
        }
        replacing(tx, false).await?;
        let at = (source.id, source.number, page);
        doing
            .correct(tx, &fact, &said, (at, fact.beside_others))
            .await?;
        replacing(tx, true).await
    })
    .await
}

impl Doing {
    async fn correct(
        self,
        tx: &mut Transaction<'_>,
        wrong: &Fact,
        said: &Said,
        (at, beside): ((Ulid, i32, i32), bool),
    ) -> laravel::Result<Ulid> {
        let from = From::Page(at.0, at.2);
        let now = self.add(tx, said, from, beside, &[wrong.id]).await?;
        self.close(tx, wrong.id, "corrected", Some(now)).await?;
        self.log_change(tx, Did::Corrected, wrong, (wrong.id, &wrong.said))
            .await?;
        self.log(tx, Did::Recorded, (now, said), at).await?;
        Ok(now)
    }
}

/// Take back the Fact `id`, which `document` says: nothing replaces it.
///
/// # Errors
///
/// As [`end`].
pub async fn retract(company: Ulid, actor: i64, document: Ulid, id: Ulid) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        let fact = to_change(tx, gate, document, id).await?;
        let doing = Doing {
            company,
            actor,
            about: fact.own,
            proposed: false,
        };
        doing.close(tx, fact.id, "retracted", None).await?;
        doing
            .log_change(tx, Did::Retracted, &fact, (fact.id, &fact.said))
            .await
    })
    .await
}

/// Those of `whose` that the person of `gate` can read, held now.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn these(
    tx: &mut Transaction<'_>,
    gate: &Gate,
    whose: Whose<'_>,
) -> laravel::Result<Vec<Fact>> {
    facts(&gate.facts(tx, whose, None, false, ONE_MORE).await?)
}

/// The Facts whose words name a person, or that are about one of
/// `contacts`, as far as an admin can read them, held or not (W11.4), up to
/// `most`, and whether there are more.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn naming(
    tx: &mut Transaction<'_>,
    gate: &Gate,
    naming: &str,
    contacts: &str,
    most: i64,
) -> laravel::Result<(Vec<Fact>, bool)> {
    let rows = gate
        .facts(tx, Whose::Naming(naming, contacts), None, true, most + 1)
        .await?;
    let most = usize::try_from(most)?;
    let more = rows.len() > most;
    Ok((facts(rows.get(..most).unwrap_or(&rows))?, more))
}

/// Erase the Fact `id` for good, held or not, with what the Activity log
/// says of it, for `reader`, an admin who can read it. Its dates stay.
///
/// # Errors
///
/// Returns 404 for one they cannot read, or the database's error.
pub async fn erase(
    _reentered: &Reentered,
    company: Ulid,
    reader: Reader,
    id: Ulid,
) -> laravel::Result<()> {
    access::within(company, reader.user, async |tx, gate| {
        let one = id.to_string();
        let found = gate.facts(tx, Whose::These(&one), None, true, 1).await?;
        if found.is_empty() {
            laravel::abort!(404)
        }
        if holds::keeps(tx, Erased::Fact, id).await? {
            invalid!(fact => holds::ERASES_NOTHING);
        }
        blank_out(tx, company, id).await?;
        let event = Event::DetailsErased { entries: 1 };
        activity::record(tx, company, Some(reader.user), &event).await?;
        exports::withdraw(tx).await
    })
    .await
}

async fn blank_out(tx: &mut Transaction<'_>, company: Ulid, id: Ulid) -> laravel::Result<()> {
    ledger::note(tx, company, Item::Fact(id), Category::Erasure).await?;
    db::query!(tx, "SELECT erase_fact({id})")
        .statement()
        .await?;
    Ok(())
}

/// Erase what a restore from backup brought back, and say whether it was
/// there (W7.4, D-199).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn erase_again(
    tx: &mut Transaction<'_>,
    company: Ulid,
    id: Ulid,
) -> laravel::Result<bool> {
    let there: Option<bool> = db::query!(
        tx,
        "SELECT EXISTS (SELECT 1 FROM facts WHERE id = {id} AND emptied_at IS NULL)"
    )
    .scalar()
    .await?;
    if there != Some(true) {
        return Ok(false);
    }
    blank_out(tx, company, id).await?;
    let event = Event::DetailsErased { entries: 1 };
    activity::record(tx, company, None, &event).await?;
    Ok(true)
}

/// That someone looked at the Facts of `record`, whether or not there are
/// any (F14.23): what nobody showed them is not said either.
///
/// # Errors
///
/// Returns the database's error.
pub async fn looked(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    (to, record): (To, Ulid),
) -> laravel::Result<()> {
    // Of our staff the log has every page already (W9.1).
    if tenancy::is_reading() {
        return Ok(());
    }
    activity::record(tx, company, Some(actor), &Event::FactsViewed { to, record }).await
}
