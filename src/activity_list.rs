//! The Activity page and its CSV (W5.4, D-162): what happened across the
//! company, for its admins, newest first, narrowed by who did it, the kind
//! of thing, one record, and days in Manila.
//!
//! `activity::read` decides which entries a person sees, and
//! `src/activity_words.rs` what each says. The file holds every entry the
//! filters find, in the same words, and is given only once its own entry is
//! in the log (`activity::export`).
//!
//! Entries in Confidential folders the admin cannot open are left out. The
//! page says so in one line that is always there, whether or not there are
//! any, and nothing here counts them (D-056, D-152): that is also why
//! another admin's export says neither how many entries it held nor that it
//! was about one record.

use std::collections::HashMap;

use laravel::db::Transaction;
use laravel::str::Ulid;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde::Serialize;

use crate::access::{self, Level};
use crate::activity::{self, Filter, From, Logged, Origin, Person, Reader, Row};
use crate::activity_words::{self, Changed, Kind, Names, Telling, Told, Who};
use crate::csv;
use crate::details::YEARS;
use crate::reentry::Reentered;
use crate::{portal, projects, scan_mail, support, tenancy, upload_links};

/// How many entries a page holds.
pub const PER_PAGE: i64 = 50;

/// The most entries one file can hold (D-162).
pub const MOST_ROWS: i64 = 50_000;

/// What an entry says when its details were blanked (D-061).
pub const ERASED: &str = "Details erased";

/// The filters and the place in the list, as the page's address asks for
/// them. What does not fit is dropped rather than refused, as in a Folder's
/// list.
#[laravel::query]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Asked {
    pub person: Option<i64>,
    pub kind: Option<Kind>,
    /// Everything about one record. The page has it in its
    /// address and is told only its name.
    #[serde(skip_serializing)]
    pub about: Option<Ulid>,
    pub from: Option<Date>,
    pub to: Option<Date>,
    /// Entries older than this one.
    #[serde(skip_serializing)]
    pub before: Option<Ulid>,
    /// Entries newer than this one.
    #[serde(skip_serializing)]
    pub after: Option<Ulid>,
}

impl Asked {
    /// These without a day no record has, or a person who is not among
    /// `people`: another company's reads as one that does not exist.
    fn fitting(self, people: &[Person], support: &[(i64, String)]) -> Self {
        let day = |day: Option<Date>| day.filter(|day| YEARS.contains(&day.year()));
        Self {
            person: self.person.filter(|id| {
                people
                    .iter()
                    .any(|person| person.user_id == *id && !person.staff)
                    || support.iter().any(|(ours, _)| ours == id)
            }),
            from: day(self.from),
            to: day(self.to),
            ..self
        }
    }

    const fn filter(&self) -> Filter {
        Filter {
            person: self.person,
            kind: self.kind,
            about: self.about,
            from: self.from,
            to: self.to,
        }
    }
}

/// What an entry is about, with its page when the reader can open it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct About {
    pub id: Ulid,
    pub name: String,
    pub href: Option<String>,
}

/// One entry on the page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Item {
    pub id: Ulid,
    /// When, in UTC (`2026-12-12T09:00:00Z`).
    pub at: String,
    pub action: String,
    #[serde(flatten)]
    pub told: Told,
    pub about: Option<About>,
}

/// Someone the list can be narrowed to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub id: i64,
    pub name: String,
}

/// A kind of entry the list can be narrowed to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KindChoice {
    pub value: Kind,
    pub label: String,
}

/// The record the list is narrowed to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Narrowed {
    /// None when the reader cannot open it, whatever the reason.
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Page {
    pub entries: Vec<Item>,
    /// The filters applied.
    pub asked: Asked,
    /// What the entries are narrowed to, if to one record.
    pub about: Option<Narrowed>,
    pub people: Vec<Choice>,
    /// The kinds of entry to choose from, in the company's own words.
    pub kinds: Vec<KindChoice>,
    /// The entry the next older page starts after, if there is one.
    pub older: Option<Ulid>,
    /// The entry the next newer page ends before, if there is one.
    pub newer: Option<Ulid>,
}

/// The page `asked` for, as `reader` may see it.
///
/// # Errors
///
/// Returns the database's error.
pub async fn page(tx: &mut Transaction<'_>, reader: Reader, asked: Asked) -> laravel::Result<Page> {
    let (names, people) = names(tx, reader).await?;
    let mut support: Vec<(i64, String)> = names.support.clone().into_iter().collect();
    support.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    let asked = asked.fitting(&people, &support);
    let filter = asked.filter();
    let (rows, older, newer) = rows(tx, reader, &filter, &asked).await?;
    let about = match asked.about {
        Some(id) => Some(Narrowed {
            name: match names.folders.get(&id) {
                Some(path) => Some(path.clone()),
                None => activity::title_of(tx, reader.user, id).await?,
            },
        }),
        None => None,
    };
    Ok(Page {
        entries: rows
            .into_iter()
            .map(|row| item(row, &names, reader))
            .collect(),
        asked,
        about,
        people: people
            .into_iter()
            .filter(|person| !person.staff)
            .map(|person| Choice {
                id: person.user_id,
                name: names
                    .people
                    .get(&person.user_id)
                    .unwrap_or(&Who::Left)
                    .words(),
            })
            .chain(support.into_iter().map(|(id, name)| Choice {
                id,
                name: Who::Support(name).words(),
            }))
            .collect(),
        kinds: Kind::ALL
            .map(|kind| KindChoice {
                value: kind,
                label: kind.label(&names.projects),
            })
            .into(),
        older,
        newer,
    })
}

/// A page of entries, and where the ones on either side start.
async fn rows(
    tx: &mut Transaction<'_>,
    reader: Reader,
    filter: &Filter,
    asked: &Asked,
) -> laravel::Result<(Vec<Row>, Option<Ulid>, Option<Ulid>)> {
    let full = usize::try_from(PER_PAGE).unwrap_or(usize::MAX);
    if let Some(entry) = asked.after {
        let mut rows = activity::read(tx, reader, filter, From::After(entry), PER_PAGE + 1).await?;
        // With no more after these, the newest page is a full one.
        if rows.len() > full {
            rows.remove(0);
            let newer = rows.first().map(|row| row.id);
            let older = rows.last().map(|row| row.id);
            return Ok((rows, older, newer));
        }
    } else if let Some(entry) = asked.before {
        let mut rows =
            activity::read(tx, reader, filter, From::Before(entry), PER_PAGE + 1).await?;
        // An entry that is not there has nothing before it.
        if !rows.is_empty() {
            let newer = rows.first().map(|row| row.id);
            let older = older(&mut rows, full);
            return Ok((rows, older, newer));
        }
    }
    let mut rows = activity::read(tx, reader, filter, From::Newest, PER_PAGE + 1).await?;
    let older = older(&mut rows, full);
    Ok((rows, older, None))
}

/// Keep a full page of `rows`, and say where the next older one starts.
fn older(rows: &mut Vec<Row>, full: usize) -> Option<Ulid> {
    let more = rows.len() > full;
    rows.truncate(full);
    rows.last().filter(|_| more).map(|row| row.id)
}

/// The names this reader may know, and everyone the list can name.
pub(crate) async fn names(
    tx: &mut Transaction<'_>,
    reader: Reader,
) -> laravel::Result<(Names, Vec<Person>)> {
    let people = activity::people(tx).await?;
    let outside = portal::names(tx).await?;
    let mut known: HashMap<i64, Who> = people
        .iter()
        .map(|person| (person.user_id, person.who()))
        .collect();
    for one in &outside {
        // Whoever works here is a colleague, wherever they came from.
        if let Some(user) = one.user_id
            && !matches!(known.get(&user), Some(Who::Member(_)))
        {
            known.insert(user, Who::Outside(one.name.clone()));
        }
    }
    let names = Names {
        folders: access::folders(tx, reader.user, Level::View)
            .await?
            .into_iter()
            .map(|folder| (folder.id, folder.path))
            .collect(),
        people: known,
        // The ids of all are ours, so none is in two places.
        outside: outside
            .into_iter()
            .map(|one| (one.id, one.name))
            .chain(upload_links::names(tx).await?)
            .chain(scan_mail::names(tx).await?)
            .collect(),
        support: support::names(tx).await?.into_iter().collect(),
        projects: projects::word(tx).await?,
    };
    Ok((names, people))
}

fn who(row: &Row, names: &Names) -> Who {
    match row.actor_id {
        None => Who::System,
        // Of what they did elsewhere, a company is told that it was us.
        Some(id)
            if let Some(name) = names.support.get(&id)
                && (row.action.starts_with("support.") || row.action.starts_with("document.")) =>
        {
            Who::Support(name.clone())
        }
        Some(id) => names.people.get(&id).cloned().unwrap_or(Who::Left),
    }
}

/// `row` in words. `where_from` puts the IP address and device in the notes.
fn told(row: &Row, by: &Who, names: &Names, reader: Reader, where_from: bool) -> Told {
    let mut values = row.payload.clone().unwrap_or_default();
    if row.action == "activity.exported"
        && row.actor_id != Some(reader.user)
        && let Some(fields) = values.as_object_mut()
    {
        // They would tell this admin of entries they cannot see.
        fields.remove("rows");
        fields.remove("about");
    }
    let mut told = activity_words::tell(
        &Telling {
            action: &row.action,
            by,
            number: row.number.or(row.version),
            ip: row.ip.as_deref().filter(|_| where_from),
            device: row.device.as_deref().filter(|_| where_from),
            subject: row.type_name.as_deref(),
            related: row.related.as_deref(),
            values: &values,
        },
        names,
    );
    if row.erased {
        told.notes.push(ERASED.to_owned());
    }
    told
}

fn about(row: &Row, names: &Names) -> Option<About> {
    let said = |name: &str| {
        row.payload
            .as_ref()
            .and_then(|payload| payload[name].as_str())
            .map(str::to_owned)
    };
    if let Some(id) = row.document_id {
        return Some(About {
            id,
            name: row
                .title
                .clone()
                .or_else(|| said("title"))
                .unwrap_or_else(|| "A deleted Document".to_owned()),
            href: row.opens.then(|| format!("/documents/{id}")),
        });
    }
    let page = match row.subject_type.as_deref() {
        Some("contact") => Some("contacts"),
        Some("project") => Some("projects"),
        _ => None,
    };
    if let (Some(page), Some(id), Some(name)) = (page, row.subject_id, &row.record) {
        return Some(About {
            id,
            name: name.clone(),
            href: row.record_listed.then(|| format!("/{page}/{id}")),
        });
    }
    if row.subject_type.as_deref() != Some("folder") {
        return None;
    }
    let id = row.subject_id?;
    Some(match names.folders.get(&id) {
        Some(path) if !row.folder_gone => About {
            id,
            name: path.clone(),
            href: Some(format!("/folders?folder={id}&tab=access")),
        },
        _ => About {
            id,
            name: said("name").unwrap_or_else(|| "A deleted Folder".to_owned()),
            href: None,
        },
    })
}

pub(crate) fn item(row: Row, names: &Names, reader: Reader) -> Item {
    Item {
        told: told(&row, &who(&row, names), names, reader, true),
        about: about(&row, names),
        id: row.id,
        at: row.at,
        action: row.action,
    }
}

/// A CSV of every entry `asked` finds, for `reader` to take away: at most
/// `most`, and only with its own entry in the log. It takes the proof of a
/// recent password (D-143).
///
/// # Errors
///
/// Returns what `activity::export` returns; then there is no file.
pub async fn export(
    _reentered: &Reentered,
    company: Ulid,
    reader: Reader,
    asked: Asked,
    most: i64,
    origin: &Origin,
) -> laravel::Result<(String, Logged)> {
    let (people, support) = tenancy::within(company, async |tx| {
        Ok((activity::people(tx).await?, support::names(tx).await?))
    })
    .await?;
    let filter = asked.fitting(&people, &support).filter();
    let (rows, (names, _), logged) = activity::export(
        company,
        reader,
        &filter,
        most,
        origin,
        async |tx: &mut Transaction<'_>| names(tx, reader).await,
    )
    .await?;
    Ok((sheet(&rows, &names, reader), logged))
}

const COLUMNS: [&str; 7] = [
    "Time (Asia/Manila)",
    "Who",
    "What happened",
    "About",
    "Details",
    "IP address",
    "Device",
];

fn sheet(rows: &[Row], names: &Names, reader: Reader) -> String {
    let mut file = String::from(csv::MARK);
    file += &csv::line(COLUMNS.map(str::to_owned));
    for row in rows {
        let by = who(row, names);
        let told = told(row, &by, names, reader, false);
        let details: Vec<_> = told.changes.iter().map(changed).chain(told.notes).collect();
        file += &csv::line([
            in_manila(&row.at),
            by.words(),
            told.did,
            about(row, names).map_or_else(String::new, |about| about.name),
            details.join("; "),
            row.ip.clone().unwrap_or_default(),
            row.device.clone().unwrap_or_default(),
        ]);
    }
    file
}

/// "Title: Lease → Lease of Unit 3B", as the page shows it.
pub(crate) fn changed(change: &Changed) -> String {
    let label = &change.label;
    match (&change.from, &change.to) {
        (Some(from), Some(to)) => format!("{label}: {from} → {to}"),
        (None, Some(to)) => format!("{label}: added {to}"),
        (Some(from), None) => format!("{label}: removed {from}"),
        (None, None) => label.clone(),
    }
}

/// "2026-12-22 15:04:05 +08:00": the zone is stated, for a reader elsewhere
/// (W1.12).
pub(crate) fn in_manila(at: &str) -> String {
    at.parse::<Timestamp>()
        .ok()
        .and_then(|moment| moment.in_tz("Asia/Manila").ok())
        .map_or_else(
            || at.to_owned(),
            |moment| moment.strftime("%Y-%m-%d %H:%M:%S %:z").to_string(),
        )
}

/// What a file is called: the day it was made, in Manila.
///
/// # Errors
///
/// When the clock cannot be read as a day.
pub fn file_name() -> laravel::Result<String> {
    Ok(format!(
        "recordant-activity-{}.csv",
        crate::details::today()?
    ))
}
