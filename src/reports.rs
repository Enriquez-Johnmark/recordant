//! Reports (W10.7, D-232): how many Documents there are of each type, what
//! expires, what waits in the Inbox, and which checklists are not complete.
//!
//! Each counts for the person who looks, from what they can open at that
//! moment, in the one query that lists it (`src/access.rs`); nothing is
//! counted for everyone and then narrowed, and nothing is kept. The page
//! says the same sentence about that whether or not something was left out
//! (D-056).
//!
//! A CSV holds the whole report. It takes the proof of a recent password and
//! is given only once its entry is in the log, which says which report it
//! was and not what was in it.

use laravel::Enum;
use laravel::db::Transaction;
use laravel::str::Ulid;
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};

use crate::abilities::{Abilities, Ability};
use crate::access::{self, Level, Seen};
use crate::activity::{self, Logged, Origin};
use crate::activity_list::in_manila;
use crate::activity_words::thousands;
use crate::csv;
use crate::details;
use crate::links::To;
use crate::reentry::Reentered;
use crate::tenancy;

/// How many lines a page holds.
pub const PER_PAGE: i64 = 50;

/// The most lines one file can hold.
pub const MOST_ROWS: i64 = 100_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Report {
    #[default]
    Types,
    Expiring,
    Inbox,
    Missing,
}

impl Report {
    /// What the log and the file's name call it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Types => "types",
            Self::Expiring => "expiring",
            Self::Inbox => "inbox",
            Self::Missing => "missing",
        }
    }
}

/// When a Document expires, for the report on that.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
pub enum When {
    #[default]
    #[serde(rename = "30")]
    Days30,
    #[serde(rename = "60")]
    Days60,
    #[serde(rename = "90")]
    Days90,
    /// Its day has passed.
    #[serde(rename = "passed")]
    Passed,
}

impl When {
    /// The first and the last day of it, seen on `today`.
    fn days(self, today: Date) -> laravel::Result<(Option<Date>, Option<Date>)> {
        let within = |days: i32| today.checked_add(days.days());
        Ok(match self {
            Self::Days30 => (Some(today), Some(within(30)?)),
            Self::Days60 => (Some(today), Some(within(60)?)),
            Self::Days90 => (Some(today), Some(within(90)?)),
            Self::Passed => (None, Some(within(-1)?)),
        })
    }
}

/// Which report, as the page's address asks for it.
#[laravel::query]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    #[serde(default)]
    pub report: Report,
    #[serde(default)]
    pub when: When,
    #[serde(default)]
    pub page: Option<i64>,
}

/// Who looks.
#[derive(Clone, Copy, Debug)]
pub struct Viewer {
    pub user: i64,
    pub abilities: Abilities,
}

/// The Documents of one type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, laravel::db::FromRow)]
pub struct OfType {
    pub id: Ulid,
    pub name: String,
    pub retired: bool,
    pub documents: i64,
    pub no_official: i64,
    pub expired: i64,
}

#[derive(Debug, laravel::db::FromRow)]
pub(crate) struct ExpiringRow {
    pub id: Ulid,
    pub title: String,
    pub type_name: String,
    pub folder_id: Ulid,
    pub reference: Option<String>,
    pub expiry_date: Date,
    pub days: i32,
    pub official: bool,
    pub total: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Expiring {
    pub id: Ulid,
    pub title: String,
    pub type_name: String,
    /// The path of its Folder, as this person sees it.
    pub folder: String,
    pub reference: Option<String>,
    pub expiry_date: Date,
    /// How many days from today that is; less than none when it has passed.
    pub days: i32,
    pub official: bool,
}

/// One file that waits to be filed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, laravel::db::FromRow)]
pub struct Waiting {
    pub id: Ulid,
    pub filename: String,
    pub sender: String,
    /// When it was sent, in UTC.
    pub sent_at: String,
    /// How many days ago that was, by the days in Manila.
    pub days: i32,
    #[serde(skip)]
    pub total: i64,
}

/// How many files wait, by how long they have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, laravel::db::FromRow)]
pub struct Ages {
    pub today: i64,
    pub week: i64,
    pub month: i64,
    pub longer: i64,
}

#[derive(Debug, laravel::db::FromRow)]
pub(crate) struct MissingRow {
    pub record: Ulid,
    pub project: bool,
    pub name: String,
    pub checklist: String,
    pub types: i64,
    #[db(json)]
    pub missing: Vec<String>,
    #[db(json)]
    pub expired: Vec<String>,
    pub total: i64,
}

/// A Contact or a Project whose checklist is not complete.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Missing {
    pub to: &'static str,
    pub id: Ulid,
    pub name: String,
    pub checklist: String,
    /// How many types are on the checklist.
    pub types: i64,
    pub missing: Vec<String>,
    pub expired: Vec<String>,
}

/// The lines of a report, or of one page of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "report", rename_all = "snake_case")]
pub enum Lines {
    Types { lines: Vec<OfType> },
    Expiring { lines: Vec<Expiring> },
    Inbox { ages: Ages, lines: Vec<Waiting> },
    Missing { lines: Vec<Missing> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Page {
    #[serde(flatten)]
    pub lines: Lines,
    pub when: When,
    pub page: i64,
    pub per_page: i64,
    pub total: i64,
}

/// The page of a report that `asked` names. One past the end is the first.
///
/// # Errors
///
/// Returns the database's error.
pub async fn page(company: Ulid, viewer: Viewer, asked: Asked) -> laravel::Result<Page> {
    let page = asked.page.unwrap_or(1).clamp(1, i64::MAX / PER_PAGE);
    tenancy::within(company, async |tx| {
        let mut page = page;
        let mut found = lines(tx, viewer, asked, ((page - 1) * PER_PAGE, PER_PAGE)).await?;
        if found.1 == 0 && page > 1 {
            page = 1;
            found = lines(tx, viewer, asked, (0, PER_PAGE)).await?;
        }
        let (lines, total) = found;
        Ok(Page {
            lines,
            when: asked.when,
            page,
            per_page: PER_PAGE,
            total,
        })
    })
    .await
}

/// `most` lines after the first `skip`, and how many there are in all: none
/// when these are past the end.
async fn lines(
    tx: &mut Transaction<'_>,
    viewer: Viewer,
    asked: Asked,
    place: (i64, i64),
) -> laravel::Result<(Lines, i64)> {
    let (user, today) = (viewer.user, details::today()?);
    Ok(match asked.report {
        Report::Types => {
            let lines = access::documents_by_type(tx, user, today).await?;
            let total = i64::try_from(lines.len())?;
            (Lines::Types { lines }, total)
        }
        Report::Expiring => {
            let days = asked.when.days(today)?;
            let rows = access::expiring(tx, user, today, days, place).await?;
            let total = rows.first().map_or(0, |row| row.total);
            let seen = access::folders(tx, user, Level::View).await?;
            let lines = rows.into_iter().map(|row| expiring(row, &seen)).collect();
            (Lines::Expiring { lines }, total)
        }
        Report::Inbox => {
            let everyone = viewer.abilities.has(Ability::InboxReview);
            let ages = access::inbox_ages(tx, (user, everyone), today).await?;
            let lines = access::waiting_in_inbox(tx, (user, everyone), today, place).await?;
            let total = lines.first().map_or(0, |line| line.total);
            (Lines::Inbox { ages, lines }, total)
        }
        Report::Missing => {
            let rows = access::incomplete(tx, user, today, place).await?;
            let total = rows.first().map_or(0, |row| row.total);
            let lines = rows.into_iter().map(missing).collect();
            (Lines::Missing { lines }, total)
        }
    })
}

fn expiring(row: ExpiringRow, seen: &[Seen]) -> Expiring {
    Expiring {
        id: row.id,
        title: row.title,
        type_name: row.type_name,
        folder: access::path_of(seen, row.folder_id),
        reference: row.reference,
        expiry_date: row.expiry_date,
        days: row.days,
        official: row.official,
    }
}

fn missing(row: MissingRow) -> Missing {
    let to = if row.project {
        To::Project
    } else {
        To::Contact
    };
    Missing {
        to: to.name(),
        id: row.record,
        name: row.name,
        checklist: row.checklist,
        types: row.types,
        missing: row.missing,
        expired: row.expired,
    }
}

/// The whole report as a CSV, and the receipt that its entry is in the log.
/// It takes the proof of a recent password (D-143).
///
/// # Errors
///
/// A form error on `rows` when there are more than `most` lines, with
/// nothing logged; a 503 when the entry cannot be written; or the
/// database's error. Then there is no file.
pub async fn export(
    _reentered: &Reentered,
    company: Ulid,
    viewer: Viewer,
    asked: Asked,
    most: i64,
    origin: &Origin,
) -> laravel::Result<(String, Logged)> {
    let ((lines, total), words) = tenancy::within(company, async |tx| {
        let found = lines(tx, viewer, asked, (0, most)).await?;
        Ok((found, crate::projects::word(tx).await?))
    })
    .await?;
    if total > most {
        invalid!(rows => format!(
            "This report has more than {} lines, the most one file can hold.",
            thousands(&most.to_string())
        ));
    }
    let as_of = in_manila(&laravel::now().to_string());
    let file = sheet(&lines, &words.one, &as_of);
    let logged = activity::record_report(company, viewer.user, asked.report.name(), origin).await?;
    Ok((file, logged))
}

/// The last column of every file: when its lines were so, with the time zone
/// (W1.12). What has expired and how long something waits is of that day.
const AS_OF: &str = "As of (Asia/Manila)";

fn sheet(lines: &Lines, project: &str, as_of: &str) -> String {
    let mut file = String::from(csv::MARK);
    let mut line = |cells: Vec<String>| {
        file += &csv::line(cells);
    };
    let names = |names: &[&str]| -> Vec<String> {
        let all = names.iter().chain(&[AS_OF]);
        all.map(|name| (*name).to_owned()).collect()
    };
    let yes = |yes: bool| if yes { "Yes" } else { "No" }.to_owned();
    match lines {
        Lines::Types { lines } => {
            line(names(&[
                "Document type",
                "Documents",
                "Without an Official Version",
                "Expired",
            ]));
            for one in lines {
                line(vec![
                    one.name.clone(),
                    one.documents.to_string(),
                    one.no_official.to_string(),
                    one.expired.to_string(),
                    as_of.to_owned(),
                ]);
            }
        }
        Lines::Expiring { lines } => {
            line(names(&[
                "Expiry date",
                "Title",
                "Document type",
                "Folder",
                "Reference",
                "Has an Official Version",
            ]));
            for one in lines {
                line(vec![
                    one.expiry_date.to_string(),
                    one.title.clone(),
                    one.type_name.clone(),
                    one.folder.clone(),
                    one.reference.clone().unwrap_or_default(),
                    yes(one.official),
                    as_of.to_owned(),
                ]);
            }
        }
        Lines::Inbox { lines, .. } => {
            line(names(&[
                "Sent (Asia/Manila)",
                "Days waiting",
                "File",
                "Sent by",
            ]));
            for one in lines {
                line(vec![
                    in_manila(&one.sent_at),
                    one.days.to_string(),
                    one.filename.clone(),
                    one.sender.clone(),
                    as_of.to_owned(),
                ]);
            }
        }
        Lines::Missing { lines } => {
            line(names(&["Kind", "Name", "Checklist", "Missing", "Expired"]));
            for one in lines {
                let kind = if one.to == To::Project.name() {
                    project
                } else {
                    "Contact"
                };
                line(vec![
                    kind.to_owned(),
                    one.name.clone(),
                    one.checklist.clone(),
                    one.missing.join("; "),
                    one.expired.join("; "),
                    as_of.to_owned(),
                ]);
            }
        }
    }
    file
}
