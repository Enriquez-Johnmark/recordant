//! Projects (W6.2, D-120, D-164): the work a company's Documents belong to.
//!
//! - Who sees and changes them is as for Contacts: `contacts::may_change`.
//! - A Project has at most one main Contact. When that Contact is deleted
//!   the Project keeps it, and says so.
//! - No two Projects have the same code, whatever the capitals. A deleted
//!   one gives its code back, so restoring it may need another.
//! - Each company has its own word for them ([`Word`]): Matter, Case, or
//!   what it types. Nothing here says "Project" to a person, so no message
//!   needs the word.

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::time::civil::Date;
use laravel::validation::{InvalidInput, invalid};
use serde::{Deserialize, Serialize};

use crate::abilities::Abilities;
use crate::activity::{self, Event, Who};
use crate::contacts::changing;
use crate::forms::{Change, blank, day, filled, line};
use crate::links::To;
use crate::merges::{self, Merged};
use crate::tenancy;

/// How many Projects a page of the list holds.
pub const PER_PAGE: i64 = 50;

/// A save from a page someone else's save has overtaken.
pub const STALE: &str = "Someone changed this meanwhile. Reload the page and try again.";
/// Someone who may only see Projects.
pub const NOT_YOURS: &str = "Only people who can file Documents can add or change these.";
/// What was typed for the Contact is none of the company's.
pub const NO_CONTACT: &str = "Choose a Contact from the list, or leave this empty.";

/// How far along a Project is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Active,
    OnHold,
    Closed,
}

impl Status {
    pub const ALL: [Self; 3] = [Self::Active, Self::OnHold, Self::Closed];

    /// The name the database stores.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::OnHold => "on_hold",
            Self::Closed => "closed",
        }
    }

    /// What a person reads.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::OnHold => "On hold",
            Self::Closed => "Closed",
        }
    }

    /// The status a stored name stands for.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|status| status.name() == name)
    }
}

/// What a Project holds, as kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Card {
    pub name: String,
    pub code: Option<String>,
    pub contact_id: Option<Ulid>,
    /// That Contact's name, for people to read.
    pub contact: Option<String>,
    pub status: Status,
    pub starts_on: Option<Date>,
    pub ends_on: Option<Date>,
}

/// A Project as typed.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sent<'a> {
    pub name: Option<&'a str>,
    pub code: Option<&'a str>,
    /// The Contact's id.
    pub contact: Option<&'a str>,
    pub status: Option<&'a str>,
    pub starts_on: Option<&'a str>,
    pub ends_on: Option<&'a str>,
}

/// The Project `sent` describes. `before` is what it was: a Contact deleted
/// since may stay, but cannot be chosen anew.
async fn fitting(
    tx: &mut Transaction<'_>,
    sent: &Sent<'_>,
    before: Option<&Card>,
) -> laravel::Result<Card> {
    let mut errors = InvalidInput::new();
    let mut wrong = |field: &str, message: &str| {
        errors.add(field.to_owned(), message.to_owned());
    };
    let name = line("name", sent.name, 200, &mut wrong);
    if name.is_none() && blank(sent.name) {
        wrong("name", "Enter the name.");
    }
    let code = line("code", sent.code, 40, &mut wrong);
    let status = match (filled(sent.status), before) {
        (None, None) => Some(Status::Active),
        (status, _) => status.and_then(Status::from_name),
    };
    if status.is_none() {
        wrong("status", "Choose Active, On hold or Closed.");
    }
    let starts_on = day("starts_on", "start date", sent.starts_on, &mut wrong);
    let ends_on = day("ends_on", "end date", sent.ends_on, &mut wrong);
    if let (Some(start), Some(end)) = (starts_on, ends_on)
        && end < start
    {
        wrong("ends_on", "The end date is before the start date.");
    }
    let mut contact = None;
    if let Some(typed) = filled(sent.contact) {
        if let Ok(id) = typed.parse::<Ulid>() {
            // It may have been merged since it was chosen (D-225).
            let id = merges::standing(tx, (To::Contact, id)).await?;
            let kept = before.and_then(|card| card.contact_id);
            let name: Option<String> = db::query!(
                tx,
                "SELECT name FROM contacts WHERE id = {id} AND (deleted_at IS NULL OR id = {kept})"
            )
            .scalar()
            .await?;
            contact = name.map(|name| (id, name));
        }
        if contact.is_none() {
            wrong("contact", NO_CONTACT);
        }
    }
    let (Some(name), Some(status), true) = (name, status, errors.is_empty()) else {
        return Err(errors.into());
    };
    let (contact_id, contact) = contact.unzip();
    Ok(Card {
        name,
        code,
        contact_id,
        contact,
        status,
        starts_on,
        ends_on,
    })
}

/// Refuse a `code` that a Project other than `except` has. One at a time in
/// a company, so two saves at once cannot both find it free.
async fn refuse_taken_code(
    tx: &mut Transaction<'_>,
    company: Ulid,
    code: Option<&str>,
    except: Ulid,
) -> laravel::Result<()> {
    let Some(code) = code else { return Ok(()) };
    if let Some(holder) = code_holder(tx, company, code, except).await? {
        invalid!(code => format!("“{holder}” already has this code."));
    }
    Ok(())
}

/// The name of the Project other than `except` that has this `code`. Whoever
/// asks has the turn until the transaction ends.
pub(crate) async fn code_holder(
    tx: &mut Transaction<'_>,
    company: Ulid,
    code: &str,
    except: Ulid,
) -> laravel::Result<Option<String>> {
    let turn = format!("the codes of {company}");
    db::query!(
        tx,
        "SELECT pg_advisory_xact_lock(hashtextextended({turn}, 0))"
    )
    .statement()
    .await?;
    db::query!(
        tx,
        "SELECT name FROM projects
         WHERE deleted_at IS NULL AND lower(code) = lower({code}) AND id <> {except}"
    )
    .scalar()
    .await
}

/// Warn, under `already_there`, when a Project other than `except` has this
/// name and the same Contact, or none either.
async fn warn_of_similar(
    tx: &mut Transaction<'_>,
    card: &Card,
    except: Ulid,
) -> laravel::Result<()> {
    let same: Option<String> = db::query!(
        tx,
        "SELECT p.name FROM projects p
         LEFT JOIN contacts c ON c.company_id = p.company_id AND c.id = p.contact_id
         WHERE p.deleted_at IS NULL AND lower(p.name) = lower({card.name})
           AND coalesce(c.merged_into, c.id) IS NOT DISTINCT FROM {card.contact_id} AND p.id <> {except}
         ORDER BY p.id LIMIT 1"
    )
    .scalar()
    .await?;
    if let Some(same) = same {
        let message = match &card.contact {
            Some(contact) => format!("“{same}” is already there for {contact}."),
            None => format!("“{same}” is already there."),
        };
        invalid!(already_there => message);
    }
    Ok(())
}

/// Which Projects to list, by status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Shown {
    /// Those not closed.
    #[default]
    Open,
    Active,
    OnHold,
    Closed,
    All,
}

impl Shown {
    /// What an address asks for; those not closed when it asks for nothing
    /// there is.
    #[must_use]
    pub fn from_name(name: Option<&str>) -> Self {
        match name {
            Some("active") => Self::Active,
            Some("on_hold") => Self::OnHold,
            Some("closed") => Self::Closed,
            Some("all") => Self::All,
            _ => Self::Open,
        }
    }

    const fn statuses(self) -> &'static str {
        match self {
            Self::Open => "active,on_hold",
            Self::Active => "active",
            Self::OnHold => "on_hold",
            Self::Closed => "closed",
            Self::All => "active,on_hold,closed",
        }
    }
}

/// What the list of Projects is asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Asked {
    /// Part of a name, a code or the Contact's name.
    pub q: Option<String>,
    pub status: Shown,
    /// Of one Contact only.
    pub contact: Option<Ulid>,
}

/// A Project in the list.
#[derive(Debug, Serialize, db::FromRow)]
pub struct Listed {
    pub id: Ulid,
    pub name: String,
    pub code: Option<String>,
    pub status: String,
    pub starts_on: Option<Date>,
    pub ends_on: Option<Date>,
    pub contact_id: Option<Ulid>,
    pub contact: Option<String>,
    pub contact_deleted: bool,
    #[serde(skip)]
    pub total: i64,
}

/// Page `page` (from 1) of the Projects that match, `per_page` of them, the
/// closed ones last and then by name; and how many match in all.
///
/// # Errors
///
/// Returns the database's error.
pub async fn list(
    tx: &mut Transaction<'_>,
    asked: &Asked,
    page: i64,
    per_page: i64,
) -> laravel::Result<(Vec<Listed>, i64)> {
    let text = asked.q.as_deref();
    let statuses = asked.status.statuses();
    let contacts = match asked.contact {
        Some(id) => Some(merges::one_subject(tx, (To::Contact, id)).await?),
        None => None,
    };
    let skip = (page - 1) * per_page;
    let rows = db::query!(
        tx,
        "SELECT p.id, p.name, p.code, p.status, p.starts_on, p.ends_on,
                c.id AS contact_id, c.name AS contact, c.deleted_at IS NOT NULL AS contact_deleted,
                count(*) OVER () AS total
         FROM projects p
         LEFT JOIN contacts o ON o.company_id = p.company_id AND o.id = p.contact_id
         LEFT JOIN contacts c ON c.company_id = o.company_id AND c.id = coalesce(o.merged_into, o.id)
         WHERE p.deleted_at IS NULL
           AND p.status = ANY (string_to_array({statuses}, ','))
           AND ({contacts}::text IS NULL OR p.contact_id = ANY (string_to_array({contacts}, ',')))
           AND ({text}::text IS NULL
                OR strpos(lower(p.name), lower({text})) > 0
                OR strpos(lower(p.code), lower({text})) > 0
                OR strpos(lower(c.name), lower({text})) > 0
                -- By a duplicate that was merged into it (D-225).
                OR EXISTS (SELECT 1 FROM projects m
                           WHERE m.merged_into = p.id
                             AND (strpos(lower(m.name), lower({text})) > 0 OR strpos(lower(m.code), lower({text})) > 0)))
         ORDER BY p.status = 'closed', lower(p.name), p.id
         LIMIT {per_page} OFFSET {skip}"
    )
    .select_as::<Listed>()
    .await?;
    let total = rows.first().map_or(0, |row| row.total);
    Ok((rows, total))
}

/// A Project to choose in a form.
#[derive(Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Choice {
    pub id: Ulid,
    pub name: String,
    pub code: Option<String>,
}

/// The first ten Projects whose name or code holds `text`, those that start
/// with it first.
///
/// # Errors
///
/// Returns the database's error.
pub async fn choices(tx: &mut Transaction<'_>, text: &str) -> laravel::Result<Vec<Choice>> {
    db::query!(
        tx,
        "SELECT id, name, code FROM projects
         WHERE deleted_at IS NULL
           AND (strpos(lower(name), lower({text})) > 0 OR strpos(lower(code), lower({text})) > 0)
         ORDER BY NOT (starts_with(lower(name), lower({text}))
                       OR starts_with(lower(coalesce(code, '')), lower({text}))),
                  lower(name), id
         LIMIT 10"
    )
    .select_as::<Choice>()
    .await
}

/// The name of one of the company's Projects, deleted or not, or of the one
/// it was merged into.
///
/// # Errors
///
/// Returns the database's error.
pub async fn name_of(tx: &mut Transaction<'_>, id: Ulid) -> laravel::Result<Option<String>> {
    db::query!(
        tx,
        "SELECT k.name FROM projects p JOIN projects k ON k.id = coalesce(p.merged_into, p.id) WHERE p.id = {id}"
    )
    .scalar()
    .await
}

/// A Project that names a person, for a report on them (W11.4, D-215).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Naming {
    pub id: Ulid,
    pub name: String,
    pub code: Option<String>,
    pub deleted: bool,
}

/// The Projects, deleted ones too, whose name or code `naming`
/// (`search::naming`) finds.
///
/// # Errors
///
/// Returns the database's error.
pub async fn naming(tx: &mut Transaction<'_>, naming: &str) -> laravel::Result<Vec<Naming>> {
    db::query!(
        tx,
        "WITH asked AS MATERIALIZED (
             SELECT word::tsquery AS word FROM jsonb_array_elements_text({naming}::jsonb) AS a (word)
         )
         SELECT p.id, p.name, p.code, p.deleted_at IS NOT NULL AS deleted
         FROM projects p
         WHERE EXISTS (SELECT 1 FROM asked a WHERE p.words @@ a.word)
         ORDER BY lower(p.name), p.id"
    )
    .select_as::<Naming>()
    .await
}

/// One Project, for its page.
#[derive(Debug, Serialize)]
pub struct Project {
    pub id: Ulid,
    pub revision: i32,
    #[serde(flatten)]
    pub card: Card,
    pub contact_deleted: bool,
    /// When it was added, in UTC, and by whom.
    pub added_at: String,
    pub added_by: Who,
}

#[derive(db::FromRow)]
struct Row {
    revision: i32,
    name: String,
    code: Option<String>,
    status: String,
    starts_on: Option<Date>,
    ends_on: Option<Date>,
    contact_id: Option<Ulid>,
    contact: Option<String>,
    contact_deleted: bool,
    added_at: String,
    created_by: i64,
    adder: Option<String>,
}

/// The Project `id`, deleted or not as asked; its row is locked when it is
/// about to change.
async fn row(
    tx: &mut Transaction<'_>,
    id: Ulid,
    deleted: bool,
    locked: bool,
) -> laravel::Result<Project> {
    if locked {
        db::query!(tx, "SELECT id FROM projects WHERE id = {id} FOR UPDATE")
            .select()
            .await?;
    }
    let row = db::query!(
        tx,
        "SELECT p.revision, p.name, p.code, p.status, p.starts_on, p.ends_on, c.id AS contact_id,
                c.name AS contact, c.deleted_at IS NOT NULL AS contact_deleted,
                to_char(p.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS added_at,
                p.created_by, u.name AS adder
         FROM projects p
         LEFT JOIN contacts o ON o.company_id = p.company_id AND o.id = p.contact_id
         LEFT JOIN contacts c ON c.company_id = o.company_id AND c.id = coalesce(o.merged_into, o.id)
         LEFT JOIN users u ON u.id = p.created_by
         WHERE p.id = {id} AND (p.deleted_at IS NOT NULL) = {deleted} AND p.merged_into IS NULL"
    )
    .select_as::<Row>()
    .await?
    .pop();
    let Some(row) = row else { laravel::abort!(404) };
    let status = Status::from_name(&row.status)
        .ok_or_else(|| laravel::Error::msg(format!("unknown status {}", row.status)))?;
    Ok(Project {
        id,
        revision: row.revision,
        card: Card {
            name: row.name,
            code: row.code,
            contact_id: row.contact_id,
            contact: row.contact,
            status,
            starts_on: row.starts_on,
            ends_on: row.ends_on,
        },
        contact_deleted: row.contact_deleted,
        added_at: row.added_at,
        added_by: Who::new(Some(row.created_by), row.adder),
    })
}

#[derive(db::FromRow)]
struct MergedRow {
    id: Ulid,
    name: String,
    at: String,
    by: Option<String>,
    code: Option<String>,
    status: String,
    starts_on: Option<Date>,
    ends_on: Option<Date>,
    contact: Option<String>,
}

/// The duplicates merged into the Project `id`, with what is recorded of
/// each, for its page (W14.13, D-225).
///
/// # Errors
///
/// Returns the database's error.
pub async fn merged(tx: &mut Transaction<'_>, id: Ulid) -> laravel::Result<Vec<Merged>> {
    let rows = db::query!(
        tx,
        "SELECT p.id, p.name,
                to_char(p.deleted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at,
                u.name AS by, p.code, p.status, p.starts_on, p.ends_on, c.name AS contact
         FROM projects p
         LEFT JOIN contacts o ON o.company_id = p.company_id AND o.id = p.contact_id
         LEFT JOIN contacts c ON c.company_id = o.company_id AND c.id = coalesce(o.merged_into, o.id)
         LEFT JOIN users u ON u.id = p.deleted_by
         WHERE p.merged_into = {id}
         ORDER BY lower(p.name), p.id"
    )
    .select_as::<MergedRow>()
    .await?;
    let day = |day: Option<Date>| day.map(|day| day.strftime("%b %-d, %Y").to_string());
    Ok(rows
        .into_iter()
        .map(|row| Merged {
            id: row.id,
            name: row.name,
            at: row.at,
            by: row.by,
            details: merges::recorded([
                ("Code", row.code),
                (
                    "Status",
                    Status::from_name(&row.status).map(|status| status.label().to_owned()),
                ),
                ("Main Contact", row.contact),
                ("Start date", day(row.starts_on)),
                ("End date", day(row.ends_on)),
            ]),
        })
        .collect())
}

/// The Project `id`.
///
/// # Errors
///
/// Returns 404 for one that is deleted or not the company's, or the
/// database's error.
pub async fn find(tx: &mut Transaction<'_>, id: Ulid) -> laravel::Result<Project> {
    row(tx, id, false, false).await
}

/// Add the Project `sent` describes, done by `by`. Unless `anyway`, one with
/// the name and Contact of another gives a warning instead.
///
/// # Errors
///
/// 403 for someone who may not, a form error for what does not fit or is
/// already there, or the database's error.
pub async fn add(
    company: Ulid,
    by: (i64, Abilities),
    sent: &Sent<'_>,
    anyway: bool,
) -> laravel::Result<Ulid> {
    changing(company, by, NOT_YOURS, async |tx| {
        let card = fitting(tx, sent, None).await?;
        let id = str::ulid();
        refuse_taken_code(tx, company, card.code.as_deref(), id).await?;
        if !anyway {
            warn_of_similar(tx, &card, id).await?;
        }
        let (actor, status) = (by.0, card.status.name());
        db::query!(
            tx,
            "INSERT INTO projects (company_id, id, name, code, contact_id, status, starts_on, ends_on, created_by)
             VALUES ({company}, {id}, {card.name}, {card.code}, {card.contact_id}, {status},
                     {card.starts_on}, {card.ends_on}, {actor})"
        )
        .insert()
        .await?;
        let event = Event::ProjectAdded {
            project: id,
            card: &card,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        Ok(id)
    })
    .await
}

/// Change Project `id` to what `sent` describes, from a page that showed its
/// `revision`. A save that changes nothing writes nothing.
///
/// # Errors
///
/// 403 for someone who may not, 404 for one that is deleted or not the
/// company's, a form error for what does not fit, is already there or comes
/// from an older page, or the database's error.
pub async fn change(
    company: Ulid,
    by: (i64, Abilities),
    id: Ulid,
    revision: i32,
    sent: &Sent<'_>,
    anyway: bool,
) -> laravel::Result<()> {
    changing(company, by, NOT_YOURS, async |tx| {
        let before = row(tx, id, false, true).await?;
        if before.revision != revision {
            invalid!(revision => STALE);
        }
        let card = fitting(tx, sent, Some(&before.card)).await?;
        let change = Change::between(&before.card, &card);
        if change.new.is_empty() {
            return Ok(());
        }
        refuse_taken_code(tx, company, card.code.as_deref(), id).await?;
        // Only what is new can surprise them.
        let renamed = change.new.contains_key("name") || change.new.contains_key("contact_id");
        if !anyway && renamed {
            warn_of_similar(tx, &card, id).await?;
        }
        let status = card.status.name();
        // Shown as the one it was merged into, it is still its own until
        // somebody chooses another (D-225).
        let another = before.card.contact_id != card.contact_id;
        db::query!(
            tx,
            "UPDATE projects
             SET name = {card.name}, code = {card.code}, status = {status},
                 contact_id = CASE WHEN {another} THEN {card.contact_id} ELSE contact_id END,
                 starts_on = {card.starts_on}, ends_on = {card.ends_on},
                 revision = revision + 1, updated_at = now()
             WHERE id = {id}"
        )
        .update()
        .await?;
        let event = Event::ProjectChanged {
            project: id,
            change: &change,
        };
        activity::record(tx, company, Some(by.0), &event).await
    })
    .await
}

/// Delete Project `id`, for a company admin: the handler checks the ability.
/// Gives its name back.
///
/// # Errors
///
/// 404 for one that is deleted already or not the company's, or the
/// database's error.
pub async fn delete(company: Ulid, actor: i64, id: Ulid) -> laravel::Result<String> {
    tenancy::within(company, async |tx| {
        let project = row(tx, id, false, true).await?;
        db::query!(
            tx,
            "UPDATE projects
             SET deleted_at = now(), deleted_by = {actor}, revision = revision + 1, updated_at = now()
             WHERE id = {id}"
        )
        .update()
        .await?;
        let name = project.card.name;
        let event = Event::ProjectDeleted {
            project: id,
            name: &name,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        Ok(name)
    })
    .await
}

/// Restore Project `id`, for a company admin, with `code` in place of its
/// own when one is sent: its own may have been taken meanwhile. Gives its
/// name back.
///
/// # Errors
///
/// 404 for one that is not deleted or not the company's, a form error for a
/// code another has, or the database's error.
pub async fn restore(
    company: Ulid,
    actor: i64,
    id: Ulid,
    code: Option<&str>,
) -> laravel::Result<String> {
    tenancy::within(company, async |tx| {
        let before = row(tx, id, true, true).await?.card;
        let mut card = before.clone();
        if code.is_some() {
            let mut errors = InvalidInput::new();
            card.code = line("code", code, 40, &mut |field, message| {
                errors.add(field.to_owned(), message.to_owned());
            });
            if !errors.is_empty() {
                return Err(errors.into());
            }
        }
        refuse_taken_code(tx, company, card.code.as_deref(), id).await?;
        db::query!(
            tx,
            "UPDATE projects
             SET deleted_at = NULL, deleted_by = NULL, code = {card.code},
                 revision = revision + 1, updated_at = now()
             WHERE id = {id}"
        )
        .update()
        .await?;
        let event = Event::ProjectRestored {
            project: id,
            name: &card.name,
            change: &Change::between(&before, &card),
        };
        activity::record(tx, company, Some(actor), &event).await?;
        Ok(card.name)
    })
    .await
}

/// A deleted Project, for the admins' list of them.
#[derive(Debug, Serialize, db::FromRow)]
pub struct Deleted {
    pub id: Ulid,
    pub name: String,
    pub code: Option<String>,
    pub contact: Option<String>,
    /// When, in UTC.
    pub at: String,
    /// None when they have left the company.
    pub by: Option<String>,
}

/// The company's deleted Projects, the latest first.
///
/// # Errors
///
/// Returns the database's error.
pub async fn deleted(tx: &mut Transaction<'_>) -> laravel::Result<Vec<Deleted>> {
    db::query!(
        tx,
        "SELECT p.id, p.name, p.code, c.name AS contact,
                to_char(p.deleted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at,
                u.name AS by
         FROM projects p
         LEFT JOIN contacts o ON o.company_id = p.company_id AND o.id = p.contact_id
         LEFT JOIN contacts c ON c.company_id = o.company_id AND c.id = coalesce(o.merged_into, o.id)
         LEFT JOIN users u ON u.id = p.deleted_by
         WHERE p.deleted_at IS NOT NULL AND p.merged_into IS NULL
         ORDER BY p.deleted_at DESC, p.id DESC"
    )
    .select_as::<Deleted>()
    .await
}

/// What a company calls its Projects, one of them and many.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Word {
    pub one: String,
    pub many: String,
}

impl Word {
    /// "a Project", "an Engagement".
    #[must_use]
    pub fn with_article(&self) -> String {
        let vowel = self
            .one
            .starts_with(['A', 'E', 'I', 'O', 'a', 'e', 'i', 'o']);
        format!("{} {}", if vowel { "an" } else { "a" }, self.one)
    }
}

impl Default for Word {
    fn default() -> Self {
        Self {
            one: "Project".to_owned(),
            many: "Projects".to_owned(),
        }
    }
}

/// The word of the company this transaction works in.
///
/// # Errors
///
/// Returns the database's error.
pub async fn word(tx: &mut Transaction<'_>) -> laravel::Result<Word> {
    // The guard shows a company its own row alone.
    let row = db::query!(
        tx,
        "SELECT project_word AS one, project_words AS many FROM companies
         WHERE id = app_company_id() AND project_word IS NOT NULL"
    )
    .select()
    .await?
    .pop();
    row.map_or_else(
        || Ok(Word::default()),
        |row| {
            Ok(Word {
                one: row.try_get("one")?,
                many: row.try_get("many")?,
            })
        },
    )
}

/// Call the company's Projects `one` and `many`, for a company admin: the
/// handler checks the ability. They start with a capital, as every name of a
/// thing here does.
///
/// # Errors
///
/// A form error for a word that does not fit, or the database's error.
pub async fn rename(
    company: Ulid,
    actor: i64,
    one: Option<&str>,
    many: Option<&str>,
) -> laravel::Result<Word> {
    let new = Word::typed(one, many)?;
    tenancy::within(company, async |tx| put_word(tx, company, actor, &new).await).await?;
    Ok(new)
}

impl Word {
    /// The word as typed, both starting with a capital.
    ///
    /// # Errors
    ///
    /// Messages under `one` and `many` for what does not fit.
    pub(crate) fn typed(one: Option<&str>, many: Option<&str>) -> Result<Self, InvalidInput> {
        let mut errors = InvalidInput::new();
        let mut word = |field: &str, typed: Option<&str>, example: &str| {
            let mut wrong = |field: &str, message: &str| {
                errors.add(field.to_owned(), message.to_owned());
            };
            let word = line(field, typed, 30, &mut wrong);
            if blank(typed) {
                wrong(field, &format!("Enter the word, such as {example}."));
            }
            let word = word.unwrap_or_default();
            let mut letters = word.chars();
            letters.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(letters).collect()
            })
        };
        let new = Self {
            one: word("one", one, "Matter"),
            many: word("many", many, "Matters"),
        };
        if errors.is_empty() {
            Ok(new)
        } else {
            Err(errors)
        }
    }
}

/// Take `new` as the word, in a transaction of whoever calls this.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn put_word(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    new: &Word,
) -> laravel::Result<()> {
    let old = word(tx).await?;
    if old == *new {
        return Ok(());
    }
    db::query!(
        tx,
        "UPDATE companies SET project_word = {new.one}, project_words = {new.many} WHERE id = {company}"
    )
    .update()
    .await?;
    let event = Event::ProjectWordChanged { old: &old, new };
    activity::record(tx, company, Some(actor), &event).await
}
