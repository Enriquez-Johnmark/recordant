//! Document requests (W10.3, D-231): someone is asked for a Document of a
//! type, for a Contact or a Project, by a day if there is one.
//!
//! - Whoever may change Contacts and Projects asks, and only someone who can
//!   file somewhere is asked. A request gives nobody access.
//! - It is filled by a file attached for it (`crate::attaching`), at the
//!   moment that is filed and never before ([`filled`]).
//! - Open ones are on the page of the Contact or Project. One that was
//!   filled is only its two people's to see: on that page it would say that
//!   a Document exists (D-056). Which Document it is, they are told only
//!   while they can open it.
//! - What was asked for in words is gone once a request ends, and is in no
//!   log: it may name someone.

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use laravel::validation::{InvalidInput, invalid};
use serde::Serialize;

use crate::abilities::{Abilities, Ability};
use crate::access::{self, Answered};
use crate::activity::{self, Event};
use crate::activity_words::Who;
use crate::comments::Person;
use crate::contacts;
use crate::details;
use crate::document_types;
use crate::forms;
use crate::links::To;
use crate::merges;
use crate::notifications;
use crate::projects;
use crate::tenancy;

/// The most open ones a Contact or a Project has.
pub const MOST: i64 = 100;
/// The most of each list on the Requests page.
const SHOWN: i64 = 200;
/// How long one that ended stays on that page.
const KEPT_DAYS: i32 = 90;
/// How many days before its day one is reminded of, and on the day.
const BEFORE: i32 = 3;
/// What day it was a week ago is nothing to remind of any more.
const TOO_LATE: i32 = 7;

const NOBODY: &str = "Choose someone who can file Documents.";
const PASSED: &str = "Choose today or a later day.";
pub const TOO_MANY: &str = "100 requests are open here. Cancel one first.";
/// The file is for a request that was filled or cancelled meanwhile.
pub const ENDED: &str =
    "This request was filled or cancelled meanwhile. Attach the file without it.";
pub const OTHER_TYPE: &str = "This request is for another Document type.";
const NOT_THEIRS: &str = "Only whoever asked, whoever is asked, or an admin can cancel it.";

/// What someone asks for.
#[laravel::input]
#[validate(authenticated)]
pub struct Wanted {
    #[serde(default)]
    #[validate(max_length(26))]
    document_type: Option<String>,
    #[serde(default)]
    #[validate(max_length(2000))]
    needed: Option<String>,
    /// Who is asked for it.
    #[serde(default)]
    person: Option<i64>,
    #[serde(default)]
    #[validate(max_length(30))]
    due_on: Option<String>,
}

/// An open request, on the page of its Contact or Project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Open {
    pub id: Ulid,
    pub type_id: Ulid,
    pub type_name: String,
    pub needed: Option<String>,
    pub of: Who,
    pub by: Who,
    pub due_on: Option<Date>,
    pub overdue: bool,
    pub can_cancel: bool,
}

#[derive(db::FromRow)]
struct OpenRow {
    id: Ulid,
    type_id: Ulid,
    type_name: String,
    needed: Option<String>,
    asked_of: i64,
    of: Option<String>,
    asked_by: i64,
    by: Option<String>,
    due_on: Option<Date>,
}

/// What the page of a Contact or Project has of requests.
#[derive(Debug, Serialize)]
pub struct OnRecord {
    open: Vec<Open>,
    /// Who can be asked.
    people: Vec<Person>,
}

/// The open requests for `record`, those for a day first, for someone who
/// may change it: the caller has checked that.
///
/// # Errors
///
/// Returns the database's error.
pub async fn on_record(
    tx: &mut Transaction<'_>,
    (user, abilities): (i64, Abilities),
    (to, record): (To, Ulid),
) -> laravel::Result<OnRecord> {
    let (contact, project) = to.either(merges::one_subject(tx, (to, record)).await?);
    let rows = db::query!(
        tx,
        "SELECT q.id, t.id AS type_id, t.name AS type_name, q.needed, q.asked_of, o.name AS of,
                q.asked_by, b.name AS by, q.due_on
         FROM document_requests q
         JOIN document_types t ON t.company_id = q.company_id AND t.id = q.document_type_id
         LEFT JOIN users o ON o.id = q.asked_of
         LEFT JOIN users b ON b.id = q.asked_by
         WHERE q.state = 'open'
           AND (q.contact_id = ANY (string_to_array({contact}, ','))
                OR q.project_id = ANY (string_to_array({project}, ',')))
         ORDER BY q.due_on NULLS LAST, q.asked_at, q.id"
    )
    .select_as::<OpenRow>()
    .await?;
    let today = details::today()?;
    let open = rows
        .into_iter()
        .map(|row| Open {
            id: row.id,
            type_id: row.type_id,
            type_name: row.type_name,
            needed: row.needed,
            can_cancel: may_cancel((user, abilities), row.asked_of, row.asked_by),
            of: Who::new(Some(row.asked_of), row.of),
            by: Who::new(Some(row.asked_by), row.by),
            overdue: row.due_on.is_some_and(|day| day < today),
            due_on: row.due_on,
        })
        .collect();
    let people = access::people_who_file(tx).await?;
    Ok(OnRecord { open, people })
}

fn may_cancel((user, abilities): (i64, Abilities), asked_of: i64, asked_by: i64) -> bool {
    user == asked_of || user == asked_by || abilities.has(Ability::Admin)
}

/// One of a person's requests, as the Requests page shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Mine {
    pub id: Ulid,
    /// `contact` or `project`, and which.
    pub to: String,
    pub record: Ulid,
    pub name: String,
    pub type_name: Option<String>,
    pub needed: Option<String>,
    pub of: Who,
    pub by: Who,
    /// When it was asked, and when it ended, in UTC.
    pub asked_at: String,
    pub ended_at: Option<String>,
    pub ended_by: Option<Who>,
    pub due_on: Option<Date>,
    pub overdue: bool,
    /// `open`, `filled` or `cancelled`.
    pub state: String,
    /// What filled it, while they can open that.
    pub document: Option<Answered>,
}

#[derive(db::FromRow)]
struct MineRow {
    id: Ulid,
    to: String,
    record: Ulid,
    name: String,
    type_name: Option<String>,
    needed: Option<String>,
    asked_of: i64,
    of: Option<String>,
    asked_by: i64,
    by: Option<String>,
    asked_at: String,
    ended_at: Option<String>,
    ended_by: Option<i64>,
    ender: Option<String>,
    due_on: Option<Date>,
    state: String,
    document_id: Option<Ulid>,
}

/// The requests of one person.
#[derive(Debug, Serialize)]
pub struct Requests {
    /// Asked of them, and open: the first day first.
    pub to_do: Vec<Mine>,
    /// Asked by them, open ones first, and those that ended in 90 days.
    pub asked: Vec<Mine>,
}

/// What is asked of `user`, and what they asked for. A deleted Contact or
/// Project is asked nothing for until it is restored.
///
/// # Errors
///
/// Returns the database's error.
pub async fn of_person(company: Ulid, user: i64) -> laravel::Result<Requests> {
    tenancy::within(company, async |tx| {
        let rows = db::query!(
            tx,
            "SELECT q.id, CASE WHEN q.contact_id IS NULL THEN 'project' ELSE 'contact' END AS to,
                    coalesce(r.merged_into, r.id) AS record, coalesce(k.name, r.name) AS name,
                    t.name AS type_name, q.needed, q.asked_of, o.name AS of, q.asked_by, b.name AS by,
                    to_char(q.asked_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS asked_at,
                    to_char(q.ended_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ended_at,
                    q.ended_by, e.name AS ender, q.due_on, q.state, q.document_id
             FROM document_requests q
             CROSS JOIN LATERAL (
                 SELECT c.id, c.name, c.merged_into, c.deleted_at FROM contacts c
                 WHERE c.company_id = q.company_id AND c.id = q.contact_id
                 UNION ALL
                 SELECT p.id, p.name, p.merged_into, p.deleted_at FROM projects p
                 WHERE p.company_id = q.company_id AND p.id = q.project_id
             ) r
             LEFT JOIN LATERAL (
                 SELECT c.name, c.deleted_at FROM contacts c
                 WHERE c.company_id = q.company_id AND c.id = r.merged_into AND q.contact_id IS NOT NULL
                 UNION ALL
                 SELECT p.name, p.deleted_at FROM projects p
                 WHERE p.company_id = q.company_id AND p.id = r.merged_into AND q.project_id IS NOT NULL
             ) k ON true
             LEFT JOIN document_types t ON t.company_id = q.company_id AND t.id = q.document_type_id
             LEFT JOIN users o ON o.id = q.asked_of
             LEFT JOIN users b ON b.id = q.asked_by
             LEFT JOIN users e ON e.id = q.ended_by
             WHERE (q.asked_of = {user} AND q.state = 'open'
                    OR q.asked_by = {user} AND (q.state = 'open' OR q.ended_at > now() - make_interval(days => {KEPT_DAYS})))
               AND CASE WHEN r.merged_into IS NULL THEN r.deleted_at IS NULL ELSE k.deleted_at IS NULL END
             ORDER BY q.state <> 'open', q.ended_at DESC, q.due_on NULLS LAST, q.asked_at, q.id
             LIMIT {SHOWN} * 2"
        )
        .select_as::<MineRow>()
        .await?;
        let ids: Vec<Ulid> = rows.iter().filter_map(|row| row.document_id).collect();
        let answers = access::answers(tx, user, &ids).await?;
        let today = details::today()?;
        let (mut to_do, mut asked) = (Vec::new(), Vec::new());
        for row in rows {
            let (asked_of, asked_by) = (row.asked_of, row.asked_by);
            let one = Mine {
                id: row.id,
                to: row.to,
                record: row.record,
                name: row.name,
                type_name: row.type_name,
                needed: row.needed,
                of: Who::new(Some(asked_of), row.of),
                by: Who::new(Some(asked_by), row.by),
                asked_at: row.asked_at,
                ended_at: row.ended_at,
                ended_by: row.ended_by.map(|by| Who::new(Some(by), row.ender)),
                overdue: row.state == "open" && row.due_on.is_some_and(|day| day < today),
                due_on: row.due_on,
                state: row.state,
                document: answers
                    .iter()
                    .find(|one| Some(one.id) == row.document_id)
                    .cloned(),
            };
            if asked_of == user && one.state == "open" {
                to_do.push(one.clone());
            }
            if asked_by == user {
                asked.push(one);
            }
        }
        Ok(Requests { to_do, asked })
    })
    .await
}

/// What someone is told who may not change Contacts or Projects.
pub(crate) const fn refusal(to: To) -> &'static str {
    match to {
        To::Contact => contacts::NOT_YOURS,
        To::Project => projects::NOT_YOURS,
    }
}

/// `record`, held until the transaction ends.
///
/// # Errors
///
/// 404 for one that is not there or is deleted, or the database's error.
pub(crate) async fn hold(
    tx: &mut Transaction<'_>,
    (to, record): (To, Ulid),
) -> laravel::Result<()> {
    let found = match to {
        To::Contact => db::query!(
            tx,
            "SELECT id FROM contacts WHERE id = {record} AND deleted_at IS NULL FOR NO KEY UPDATE"
        )
        .select()
        .await?,
        To::Project => db::query!(
            tx,
            "SELECT id FROM projects WHERE id = {record} AND deleted_at IS NULL FOR NO KEY UPDATE"
        )
        .select()
        .await?,
    };
    if found.is_empty() {
        laravel::abort!(404)
    }
    Ok(())
}

/// Ask for what `wanted` says, for `record`. Whoever is asked is told, by
/// the Activity log's writer.
///
/// # Errors
///
/// 404 for a Contact or Project that is not there, 403 for someone who may
/// not change it, a form error for what does not fit, or the database's
/// error.
pub async fn ask(
    company: Ulid,
    actor: (i64, Abilities),
    (to, record): (To, Ulid),
    wanted: &Wanted,
) -> laravel::Result<()> {
    let today = details::today()?;
    let mut errors = InvalidInput::new();
    let mut wrong = |field: &str, message: &str| {
        errors.add(field.to_owned(), message.to_owned());
    };
    let needed = forms::line("needed", wanted.needed.as_deref(), 200, &mut wrong);
    let due_on = forms::day("due_on", "day", wanted.due_on.as_deref(), &mut wrong);
    if due_on.is_some_and(|day| day < today) {
        wrong("due_on", PASSED);
    }
    if !errors.is_empty() {
        return Err(errors.into());
    }
    contacts::changing(company, actor, refusal(to), async |tx| {
        // One at a time for each Contact or Project, so the limit holds.
        hold(tx, (to, record)).await?;
        let wanted_type = wanted
            .document_type
            .as_deref()
            .and_then(|id| id.trim().parse::<Ulid>().ok());
        if let Some(id) = wanted_type {
            document_types::keep(tx, id).await?;
        }
        let offered = document_types::offered(tx).await?;
        let Some(document_type) = wanted_type.and_then(|id| document_types::find(&offered, id))
        else {
            invalid!(document_type => document_types::NOT_OFFERED);
        };
        let people = access::people_who_file(tx).await?;
        let Some(person) = people.iter().find(|one| Some(one.id) == wanted.person) else {
            invalid!(person => NOBODY);
        };
        let (contact, project) = to.either(record);
        let open: Option<i64> = db::query!(
            tx,
            "SELECT count(*) FROM document_requests
             WHERE state = 'open' AND (contact_id = {contact} OR project_id = {project})"
        )
        .scalar()
        .await?;
        if open.unwrap_or(0) >= MOST {
            invalid!(document_type => TOO_MANY);
        }
        // Whoever is asked today for something of the day after tomorrow
        // knows; they are reminded on the day.
        let soon = today.checked_add(BEFORE.days())?;
        let reminded = due_on
            .filter(|day| *day <= soon)
            .map(|day| i64::from(if day == today { 0 } else { BEFORE }));
        let id = str::ulid();
        let (type_id, asked_of, asked_by) = (document_type.id, person.id, actor.0);
        db::query!(
            tx,
            "INSERT INTO document_requests (company_id, id, contact_id, project_id, document_type_id, needed,
                                            asked_of, asked_by, due_on, reminded_days)
             VALUES ({company}, {id}, {contact}, {project}, {type_id}, {needed}, {asked_of}, {asked_by},
                     {due_on}, {reminded})"
        )
        .insert()
        .await?;
        let event = Event::DocumentRequested {
            request: id,
            to,
            record,
            type_name: &document_type.name,
            asked_of,
            due_on,
        };
        activity::record(tx, company, Some(asked_by), &event).await
    })
    .await
}

#[derive(db::FromRow)]
struct Whose {
    contact_id: Option<Ulid>,
    project_id: Option<Ulid>,
    type_name: Option<String>,
    asked_of: i64,
    asked_by: i64,
}

/// Cancel the open request `id`, for `actor`, who is one of its two people or
/// an admin.
///
/// # Errors
///
/// 404 for one that is not there, ended already or that they may not know
/// of; 403 for someone who knows of it and may not cancel it; or the
/// database's error.
pub async fn cancel(
    company: Ulid,
    (actor, abilities): (i64, Abilities),
    id: Ulid,
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        let found = db::query!(
            tx,
            "SELECT q.contact_id, q.project_id, t.name AS type_name, q.asked_of, q.asked_by
             FROM document_requests q
             LEFT JOIN document_types t ON t.company_id = q.company_id AND t.id = q.document_type_id
             WHERE q.id = {id} AND q.state = 'open'
             FOR UPDATE OF q"
        )
        .select_as::<Whose>()
        .await?
        .pop();
        let Some(found) = found else {
            laravel::abort!(404)
        };
        if !may_cancel((actor, abilities), found.asked_of, found.asked_by) {
            if contacts::may_change(tx, actor, abilities).await? {
                laravel::abort!(403, NOT_THEIRS)
            }
            laravel::abort!(404)
        }
        db::query!(
            tx,
            "UPDATE document_requests
             SET state = 'cancelled', needed = NULL, ended_at = now(), ended_by = {actor}
             WHERE id = {id}"
        )
        .update()
        .await?;
        let (to, record) = match (found.contact_id, found.project_id) {
            (Some(contact), _) => (To::Contact, contact),
            (None, project) => (
                To::Project,
                project.ok_or_else(|| laravel::Error::msg("a request for nothing"))?,
            ),
        };
        let event = Event::RequestCancelled {
            request: id,
            to,
            record,
            type_name: found.type_name.as_deref().unwrap_or_default(),
            asked_of: found.asked_of,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// `request` when a file of `document_type` for `record` can fill it, or what
/// is wrong.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn fitting(
    tx: &mut Transaction<'_>,
    request: Ulid,
    (to, record): (To, Ulid),
    document_type: Ulid,
) -> laravel::Result<Result<(), &'static str>> {
    let (contact, project) = to.either(merges::one_subject(tx, (to, record)).await?);
    let wants: Option<Ulid> = db::query!(
        tx,
        "SELECT document_type_id FROM document_requests
         WHERE id = {request} AND state = 'open'
           AND (contact_id = ANY (string_to_array({contact}, ','))
                OR project_id = ANY (string_to_array({project}, ',')))"
    )
    .scalar()
    .await?;
    Ok(match wants {
        None => Err(ENDED),
        Some(wants) if wants != document_type => Err(OTHER_TYPE),
        Some(_) => Ok(()),
    })
}

/// `document` was just filed from the Inbox item `item`, or is what `item`
/// turned out to be: fill the request its file was sent for, if that is
/// still open and for a Document of `document_type`; none when someone chose
/// a Document that was there already. Whoever asked is told,
/// by the Activity log's writer.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn filled(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    item: Ulid,
    (document, document_type): (Ulid, Option<Ulid>),
) -> laravel::Result<()> {
    let asked_by: Option<(Ulid, i64)> = db::query!(
        tx,
        "SELECT q.id, q.asked_by
         FROM uploads u
         JOIN upload_attachments a ON a.company_id = u.company_id AND a.upload_id = u.id
         JOIN document_requests q ON q.company_id = a.company_id AND q.id = a.request_id
         WHERE u.document_id = {item} AND q.state = 'open' 
           AND ({document_type}::text IS NULL OR q.document_type_id = {document_type})"
    )
    .select_as::<(Ulid, i64)>()
    .await?
    .pop();
    let Some((request, asked_by)) = asked_by else {
        return Ok(());
    };
    let first = db::query!(
        tx,
        "UPDATE document_requests
         SET state = 'filled', needed = NULL, ended_at = now(), ended_by = {actor}, document_id = {document}
         WHERE id = {request} AND state = 'open'"
    )
    .update()
    .await?;
    // Another file for it was first.
    if first == 0 {
        return Ok(());
    }
    let event = Event::RequestFilled {
        request,
        document,
        asked_by,
    };
    activity::record(tx, company, Some(actor), &event).await
}

#[derive(db::FromRow)]
struct Due {
    id: Ulid,
    asked_of: i64,
    due_on: Date,
    step: i64,
}

/// Remind whoever is asked for what is due on `today` or in three days, once
/// each. A day that was missed is made up for, for a week.
///
/// # Errors
///
/// Returns the database's error.
pub async fn remind(company: Ulid, today: Date) -> laravel::Result<usize> {
    let (soon, past) = (
        today.checked_add(BEFORE.days())?,
        today.checked_sub(TOO_LATE.days())?,
    );
    tenancy::within(company, async |tx| {
        let due = db::query!(
            tx,
            "WITH due AS (
                 SELECT q.id, q.asked_of, q.due_on, q.reminded_days,
                        CASE WHEN q.due_on <= {today} THEN 0 ELSE {BEFORE} END::bigint AS step
                 FROM document_requests q
                 JOIN companies c ON c.id = q.company_id AND c.status = 'active' AND c.leaving_at IS NULL
                 WHERE q.state = 'open' AND q.due_on BETWEEN {past} AND {soon}
             )
             SELECT id, asked_of, due_on, step FROM due
             WHERE reminded_days IS NULL OR reminded_days > step
             ORDER BY id"
        )
        .select_as::<Due>()
        .await?;
        for one in &due {
            let (id, step) = (one.id, one.step);
            db::query!(
                tx,
                "UPDATE document_requests SET reminded_days = {step} WHERE id = {id}"
            )
            .update()
            .await?;
            notifications::remind_of_request(tx, company, id, one.asked_of, one.due_on).await?;
        }
        Ok(due.len())
    })
    .await
}

/// An open request that a name was found in (W11.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Naming {
    pub id: Ulid,
    /// `contact` or `project`, and which.
    pub to: String,
    pub record: Ulid,
    pub name: String,
    pub needed: String,
    /// When it was asked, in UTC.
    pub at: String,
}

/// The open requests that hold a name by `naming` (`search::naming`), up to
/// `most`. Cancelling one takes what it says away.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn naming(
    tx: &mut Transaction<'_>,
    naming: &str,
    most: usize,
) -> laravel::Result<Vec<Naming>> {
    let most = i64::try_from(most)?;
    db::query!(
        tx,
        "SELECT q.id, CASE WHEN q.contact_id IS NULL THEN 'project' ELSE 'contact' END AS to,
                coalesce(q.contact_id, q.project_id) AS record, coalesce(c.name, p.name) AS name, q.needed,
                to_char(q.asked_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at
         FROM document_requests q
         LEFT JOIN contacts c ON c.company_id = q.company_id AND c.id = q.contact_id
         LEFT JOIN projects p ON p.company_id = q.company_id AND p.id = q.project_id
         WHERE q.needed IS NOT NULL
           AND EXISTS (SELECT 1 FROM jsonb_array_elements_text({naming}::jsonb) AS n (word)
                       WHERE q.words @@ n.word::tsquery)
         ORDER BY q.asked_at DESC, q.id DESC
         LIMIT {most}"
    )
    .select_as::<Naming>()
    .await
}
