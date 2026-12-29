//! Retention (W11.1, D-236): how long the Documents of a type are kept, as a
//! company's admins say, and which of them are kept longer.
//!
//! - A rule is a number of years from a day of the Document, or from the day
//!   its Project closed, with what says so. None of them is ours: every type
//!   starts without one until the advisers have answered (CT-03, CT-04).
//! - It is over from the day after. The database works that out in one place,
//!   the view `retention`; a Document that lacks the day is never over.
//! - Nothing is deleted for it (D-041). An admin reads which Documents are
//!   past it, of the Folders they manage, and the page says the same sentence
//!   about the others whether there are any or not (D-056).
//! - A legal hold (`crate::holds`) keeps a Document whatever this says.

use std::collections::BTreeMap;

use laravel::Enum;
use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::time::civil::Date;
use laravel::validation::{InvalidInput, invalid};
use serde::{Deserialize, Serialize};

use crate::access::{self, Level};
use crate::activity::{self, Event};
use crate::forms::{blank, day, filled, line, lines};
use crate::holds;
use crate::{details, document_types, tenancy};

/// How many Documents a page holds.
pub const PER_PAGE: i64 = 50;

pub const YEARS_WRONG: &str = "Enter whole years, from 1 to 100.";
pub const FROM_NEEDED: &str = "Choose the day it is counted from.";
pub const SOURCE_NEEDED: &str = "Say what requires it, such as a law, a contract or your adviser.";
pub const REASON_NEEDED: &str = "Say why it is kept longer.";
pub const DAY_NEEDED: &str = "Choose the day until which it is kept.";
pub const DAY_PASSED: &str = "Choose a day after today.";

/// The day the years are counted from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum CountFrom {
    DocumentDate,
    EventDate,
    ExpiryDate,
    /// The day the last of its Projects closed.
    ProjectClosed,
}

impl CountFrom {
    pub const ALL: [Self; 4] = [
        Self::DocumentDate,
        Self::EventDate,
        Self::ExpiryDate,
        Self::ProjectClosed,
    ];

    /// The stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::DocumentDate => "document_date",
            Self::EventDate => "event_date",
            Self::ExpiryDate => "expiry_date",
            Self::ProjectClosed => "project_closed",
        }
    }

    /// The day this stored name stands for.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|from| from.name() == name)
    }

    /// As the Activity log says it, with what the company calls a Project.
    #[must_use]
    pub fn said(self, project: &str) -> String {
        match self {
            Self::DocumentDate => "the document date".to_owned(),
            Self::EventDate => "the event date".to_owned(),
            Self::ExpiryDate => "the expiry date".to_owned(),
            Self::ProjectClosed => format!("the day its {project} closed"),
        }
    }
}

/// How long the Documents of a type are kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    pub years: i32,
    pub from: CountFrom,
    /// What says so.
    pub source: String,
}

/// A rule as typed.
#[laravel::input]
#[validate(authenticated)]
pub struct TypedRule {
    #[serde(default)]
    #[validate(max_length(20))]
    pub years: Option<String>,
    #[serde(default)]
    pub from: Option<CountFrom>,
    #[serde(default)]
    #[validate(max_length(2000))]
    pub source: Option<String>,
}

impl TypedRule {
    pub(crate) fn read(&self) -> Result<Rule, InvalidInput> {
        let mut errors = InvalidInput::new();
        let years = filled(self.years.as_deref())
            .and_then(|years| years.parse::<i32>().ok())
            .filter(|years| (1..=100).contains(years));
        if years.is_none() {
            errors.add("years", YEARS_WRONG);
        }
        if self.from.is_none() {
            errors.add("from", FROM_NEEDED);
        }
        if blank(self.source.as_deref()) {
            errors.add("source", SOURCE_NEEDED);
        }
        let mut wrong = |field: &str, message: &str| {
            errors.add(field.to_owned(), message.to_owned());
        };
        let source = line("source", self.source.as_deref(), 500, &mut wrong);
        match (years, self.from, source) {
            (Some(years), Some(from), Some(source)) => Ok(Rule {
                years,
                from,
                source,
            }),
            _ => Err(errors),
        }
    }
}

#[derive(db::FromRow)]
struct RuleRow {
    id: Ulid,
    keep_years: i32,
    keep_from: CountFrom,
    keep_source: String,
}

/// The rule of each type that has one, or of `only`.
///
/// # Errors
///
/// Returns the database's error.
pub async fn rules(
    tx: &mut Transaction<'_>,
    only: Option<Ulid>,
) -> laravel::Result<BTreeMap<Ulid, Rule>> {
    Ok(db::query!(
        tx,
        "SELECT id, keep_years, keep_from, keep_source FROM document_types
         WHERE keep_years IS NOT NULL AND id = coalesce({only}, id)"
    )
    .select_as::<RuleRow>()
    .await?
    .into_iter()
    .map(|row| {
        let rule = Rule {
            years: row.keep_years,
            from: row.keep_from,
            source: row.keep_source,
        };
        (row.id, rule)
    })
    .collect())
}

/// Give `document_type` this rule.
///
/// # Errors
///
/// A form error for what does not fit; 404 for a type the company does not
/// have; or the database's error.
pub async fn set_rule(
    company: Ulid,
    actor: i64,
    document_type: Ulid,
    typed: &TypedRule,
) -> laravel::Result<()> {
    let rule = typed.read()?;
    change_rule(company, actor, document_type, Some(rule)).await
}

/// Take the rule of `document_type` away: its Documents are kept for as long
/// as nobody deletes them.
///
/// # Errors
///
/// As [`set_rule`].
pub async fn remove_rule(company: Ulid, actor: i64, document_type: Ulid) -> laravel::Result<()> {
    change_rule(company, actor, document_type, None).await
}

async fn change_rule(
    company: Ulid,
    actor: i64,
    document_type: Ulid,
    new: Option<Rule>,
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        document_types::one(tx, document_type).await?;
        put_rule(tx, company, actor, document_type, new.as_ref()).await
    })
    .await
}

/// Give a type this rule or none, in a transaction of whoever calls this and
/// has the type.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn put_rule(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    document_type: Ulid,
    new: Option<&Rule>,
) -> laravel::Result<()> {
    let old = rules(tx, Some(document_type)).await?.remove(&document_type);
    if old.as_ref() == new {
        return Ok(());
    }
    let years = new.map(|rule| rule.years);
    let from = new.map(|rule| rule.from.name());
    let source = new.map(|rule| rule.source.as_str());
    db::query!(
        tx,
        "UPDATE document_types
         SET keep_years = {years}, keep_from = {from}, keep_source = {source}, updated_at = now()
         WHERE id = {document_type}"
    )
    .update()
    .await?;
    let event = Event::TypeRetentionChanged {
        document_type,
        old: old.as_ref(),
        new,
    };
    activity::record(tx, company, Some(actor), &event).await
}

/// A Document kept longer than its type says, as typed.
#[laravel::input]
#[validate(authenticated)]
pub struct Longer {
    #[serde(default)]
    #[validate(max_length(40))]
    pub until: Option<String>,
    #[serde(default)]
    #[validate(max_length(4000))]
    pub reason: Option<String>,
}

impl Longer {
    fn read(&self, today: Date) -> Result<(Date, String), InvalidInput> {
        let mut errors = InvalidInput::new();
        if blank(self.until.as_deref()) {
            errors.add("until", DAY_NEEDED);
        }
        if blank(self.reason.as_deref()) {
            errors.add("reason", REASON_NEEDED);
        }
        let mut wrong = |field: &str, message: &str| {
            errors.add(field.to_owned(), message.to_owned());
        };
        let until = day("until", "day", self.until.as_deref(), &mut wrong);
        let reason = lines("reason", self.reason.as_deref(), 1000, &mut wrong);
        if until.is_some_and(|until| until <= today) {
            wrong("until", DAY_PASSED);
        }
        match (until, reason) {
            (Some(until), Some(reason)) if errors.is_empty() => Ok((until, reason)),
            _ => Err(errors),
        }
    }
}

/// Keep `document` until a day, whatever its type says; the longest counts.
/// One it was kept until before is replaced. For an admin who manages its
/// Folder; callers have checked `admin`.
///
/// # Errors
///
/// A form error for what does not fit, or for a day before the one its type
/// says; 404 when the person cannot open the Document, and 403 without
/// Manage; or the database's error.
pub async fn keep_longer(
    company: Ulid,
    actor: i64,
    document: Ulid,
    typed: &Longer,
) -> laravel::Result<()> {
    let (until, reason) = typed.read(details::today()?)?;
    access::within(company, actor, async |tx, gate| {
        gate.document(tx, document, Level::Manage).await?;
        access::lock_document(tx, document).await?;
        if let Some(by_type) = by_type(tx, document).await?
            && until <= by_type
        {
            let already = by_type.strftime("%b %-d, %Y");
            invalid!(until => format!(
                "Its type keeps it until {already} already. Choose a later day."
            ));
        }
        let old = longer(tx, document).await?;
        db::query!(
            tx,
            "INSERT INTO kept_longer (company_id, document_id, keep_until, reason, kept_by)
             VALUES ({company}, {document}, {until}, {reason}, {actor})
             ON CONFLICT (company_id, document_id) DO UPDATE
             SET keep_until = {until}, reason = {reason}, kept_by = {actor}, kept_at = now()"
        )
        .insert()
        .await?;
        let event = Event::DocumentKeptLonger {
            document,
            old: old.map(|old| old.until),
            until,
            reason: &reason,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// Keep `document` no longer than its type says.
///
/// # Errors
///
/// 404 when the person cannot open it or it is not kept longer, 403 without
/// Manage; or the database's error.
pub async fn keep_as_usual(company: Ulid, actor: i64, document: Ulid) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        gate.document(tx, document, Level::Manage).await?;
        access::lock_document(tx, document).await?;
        let Some(old) = longer(tx, document).await? else {
            laravel::abort!(404)
        };
        db::query!(tx, "DELETE FROM kept_longer WHERE document_id = {document}")
            .delete()
            .await?;
        let event = Event::DocumentKeptAsUsual {
            document,
            old: old.until,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// The day until which the rule of its type alone keeps `document`.
async fn by_type(tx: &mut Transaction<'_>, document: Ulid) -> laravel::Result<Option<Date>> {
    let day: Option<Option<Date>> = db::query!(
        tx,
        "SELECT (counted_from + make_interval(years => keep_years))::date FROM retention
         WHERE document_id = {document}"
    )
    .scalar()
    .await?;
    Ok(day.flatten())
}

/// Until when an admin keeps a Document, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct KeptLonger {
    pub until: Date,
    pub reason: String,
    /// None once they have left the company.
    pub by: Option<String>,
}

async fn longer(tx: &mut Transaction<'_>, document: Ulid) -> laravel::Result<Option<KeptLonger>> {
    Ok(db::query!(
        tx,
        "SELECT k.keep_until AS until, k.reason, u.name AS by
         FROM kept_longer k LEFT JOIN users u ON u.id = k.kept_by
         WHERE k.document_id = {document}"
    )
    .select_as::<KeptLonger>()
    .await?
    .pop())
}

/// What the rule of its type says of one Document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ByRule {
    #[serde(flatten)]
    pub rule: Rule,
    /// The day itself; none while it is not recorded.
    pub counted_from: Option<Date>,
    /// It counts from its Project, which is still open.
    pub still_open: bool,
}

/// How long a Document is kept, for everyone who can open it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OnDocument {
    /// None when its type has no rule.
    pub rule: Option<ByRule>,
    pub longer: Option<KeptLonger>,
    /// The last day it is kept; none while nobody can say.
    pub until: Option<Date>,
    /// Its type has a rule, and that day has passed.
    pub over: bool,
}

#[derive(db::FromRow)]
struct OfDocument {
    keep_years: i32,
    keep_from: CountFrom,
    keep_source: String,
    counted_from: Option<Date>,
    still_open: bool,
    kept_until: Option<Date>,
}

/// How long `document` is kept. Check that the person can open it first.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn of_document(
    tx: &mut Transaction<'_>,
    document: Ulid,
) -> laravel::Result<OnDocument> {
    let today = details::today()?;
    let longer = longer(tx, document).await?;
    let row = db::query!(
        tx,
        "SELECT keep_years, keep_from, keep_source, counted_from, still_open, kept_until
         FROM retention WHERE document_id = {document}"
    )
    .select_as::<OfDocument>()
    .await?
    .pop();
    let over = row
        .as_ref()
        .and_then(|row| row.kept_until)
        .is_some_and(|until| until < today);
    let until = match &row {
        Some(row) => row.kept_until,
        None => longer.as_ref().map(|longer| longer.until),
    };
    Ok(OnDocument {
        rule: row.map(|row| ByRule {
            rule: Rule {
                years: row.keep_years,
                from: row.keep_from,
                source: row.keep_source,
            },
            counted_from: row.counted_from,
            still_open: row.still_open,
        }),
        longer,
        until,
        over,
    })
}

/// Which Documents the page lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Which {
    /// Those whose last day has passed.
    #[default]
    Over,
    /// Those that lack the day their rule counts from.
    NoDay,
}

/// What the page's address asks for.
#[laravel::query]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    #[serde(default)]
    pub which: Which,
    #[serde(default)]
    pub page: Option<i64>,
}

#[derive(Debug, db::FromRow)]
pub(crate) struct Row {
    pub id: Ulid,
    pub title: String,
    pub type_name: String,
    pub folder_id: Ulid,
    pub keep_years: i32,
    pub keep_from: CountFrom,
    pub keep_source: String,
    pub counted_from: Option<Date>,
    pub kept_until: Option<Date>,
    pub kept_longer_because: Option<String>,
    pub total: i64,
}

/// A Document of the page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Listed {
    pub id: Ulid,
    pub title: String,
    pub type_name: String,
    /// The path of its Folder.
    pub folder: String,
    pub rule: Rule,
    pub counted_from: Option<Date>,
    pub until: Option<Date>,
    /// Why it was kept longer than its type says, when it was.
    pub longer: Option<String>,
    /// The legal holds that keep it all the same.
    pub holds: Vec<holds::Named>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Page {
    pub which: Which,
    pub lines: Vec<Listed>,
    pub page: i64,
    pub per_page: i64,
    pub total: i64,
    /// Whether any type of the company has a rule.
    pub rules: bool,
}

/// The page that `asked` names, for the admin `user`, of the Folders they
/// manage. One past the end is the first. Callers have checked `admin`.
///
/// # Errors
///
/// Returns the database's error.
pub async fn page(company: Ulid, user: i64, asked: Asked) -> laravel::Result<Page> {
    let today = details::today()?;
    let mut page = asked.page.unwrap_or(1).clamp(1, i64::MAX / PER_PAGE);
    tenancy::within(company, async |tx| {
        let no_day = asked.which == Which::NoDay;
        let mut rows =
            access::past_retention(tx, user, (today, no_day), (page - 1) * PER_PAGE, PER_PAGE)
                .await?;
        if rows.is_empty() && page > 1 {
            page = 1;
            rows = access::past_retention(tx, user, (today, no_day), 0, PER_PAGE).await?;
        }
        let seen = access::folders(tx, user, Level::Manage).await?;
        let documents: Vec<Ulid> = rows.iter().map(|row| row.id).collect();
        let mut holds = holds::keeping(tx, &documents).await?;
        let rules = !rules(tx, None).await?.is_empty();
        Ok(Page {
            which: asked.which,
            page,
            per_page: PER_PAGE,
            total: rows.first().map_or(0, |row| row.total),
            rules,
            lines: rows
                .into_iter()
                .map(|row| Listed {
                    folder: access::path_of(&seen, row.folder_id),
                    holds: holds.remove(&row.id).unwrap_or_default(),
                    id: row.id,
                    title: row.title,
                    type_name: row.type_name,
                    rule: Rule {
                        years: row.keep_years,
                        from: row.keep_from,
                        source: row.keep_source,
                    },
                    counted_from: row.counted_from,
                    until: row.kept_until,
                    longer: row.kept_longer_because,
                })
                .collect(),
        })
    })
    .await
}

/// That a Document is to be kept still, and until when if anyone can say.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Kept {
    pub until: Option<Date>,
}

/// Those of `documents` whose retention is not over. One whose type has no
/// rule and that nobody keeps longer is not among them.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn not_over(
    tx: &mut Transaction<'_>,
    documents: &[Ulid],
) -> laravel::Result<BTreeMap<Ulid, Kept>> {
    let (documents, today) = (activity::listed(documents), details::today()?);
    let rows = db::query!(
        tx,
        // A list the view is asked for, not one it is joined to: that works
        // out every Document of the company first.
        "WITH r AS MATERIALIZED (
             SELECT document_id, kept_until FROM retention
             WHERE document_id = ANY (string_to_array({documents}, ','))
         )
         SELECT w.id, CASE WHEN r.document_id IS NULL THEN k.keep_until ELSE r.kept_until END AS until
         FROM unnest(string_to_array({documents}, ',')) AS w (id)
         LEFT JOIN r ON r.document_id = w.id
         LEFT JOIN kept_longer k ON k.document_id = w.id
         WHERE (r.document_id IS NOT NULL AND (r.kept_until IS NULL OR r.kept_until >= {today}))
            OR (r.document_id IS NULL AND k.keep_until >= {today})"
    )
    .select_as::<(Ulid, Option<Date>)>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, until)| (id, Kept { until }))
        .collect())
}

/// A Document that is kept longer for a reason with a name someone looks for
/// (W11.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Naming {
    pub document: Ulid,
    pub title: String,
    pub reason: String,
}
