//! Support access (W9.1, D-057, D-234): someone of our staff reads in a
//! company for some hours, once an admin of it said so and chose what they
//! may see.
//!
//! - It is off unless `SUPPORT_ACCESS` says otherwise: the first client is
//!   promised that our staff see no Document (D-095).
//! - What they may see is worked out where everyone's is: `folder_access()`
//!   gives them View on the Folders the admin chose, `abilities::in_company`
//!   the right to be there. Nothing here decides that a second time.
//! - Both ask the time themselves, so access ends with nobody doing anything.
//! - They change nothing: `as_support` (src/http/middleware/support.rs) lets
//!   only the pages of [`opens`] through, each written in the company's
//!   Activity log first, and PostgreSQL refuses to write in any transaction
//!   of such a request (`tenancy::reading`).

use laravel::config::Section;
use laravel::db::{self, Transaction};
use laravel::http::Method;
use laravel::mail::{self, Mailable};
use laravel::prelude::*;
use laravel::str::{self, Ulid};
use laravel::validation::invalid;
use serde::Serialize;

use crate::access::{self, Level, Seen};
use crate::activity::{self, Event};
use crate::confidential::{self, Recipient};
use crate::mail::{SupportAsked, SupportEmergency, manila};
use crate::reentry::Reentered;
use crate::tenancy::{self, Named};
use crate::{leaving, security};

/// Whether our staff can ask at all.
#[derive(Clone, Section)]
pub struct Support {
    #[env("SUPPORT_ACCESS", default = false)]
    pub on: bool,
}

/// How long an admin has to answer.
pub const HOURS_TO_ANSWER: i64 = 12;
/// How long access lasts unless someone says otherwise, and at most.
pub const HOURS: i16 = 4;
pub const MOST_HOURS: i16 = 24;
/// How many past ones the company's page lists.
const LISTED: i64 = 50;

/// What someone of ours is told who has asked this company already.
pub const ASKED_ALREADY: &str =
    "You have asked this company already, or are let in. Withdraw or end that first.";
/// And of a company whose contract has ended.
pub const LEAVING: &str = "This company’s contract has ended, so nobody can be let in any more.";
/// What an admin is told of a request that was answered, withdrawn or too old.
pub const OVER: &str = "This request is no longer waiting for an answer.";
/// What someone of ours is told who tries to change something.
pub const READ_ONLY: &str = "You’re here as support, so you can look and change nothing.";

/// The support access a session is using.
const SESSION: &str = "support_access";

pub fn on() -> bool {
    laravel::config().section::<Support>().on
}

/// Someone of ours in a company, at this moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visit {
    pub access: Ulid,
    pub company: Named,
    /// Until when, in UTC.
    pub until: String,
}

/// The company this session is let into, while it is.
///
/// # Errors
///
/// Returns the database's error.
pub async fn visit(session: &Session, user_id: i64) -> laravel::Result<Option<Visit>> {
    let Some(access) = session.get::<Ulid>(SESSION) else {
        return Ok(None);
    };
    of(user_id, access).await
}

async fn of(user_id: i64, access: Ulid) -> laravel::Result<Option<Visit>> {
    if !on() {
        return Ok(None);
    }
    let row = db::query!(
        "SELECT company_id, name,
                to_char(ends_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS until
         FROM support_access_of({user_id}, {access})"
    )
    .select_one()
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(Visit {
        access,
        company: Named {
            id: row.try_get("company_id")?,
            name: row.try_get("name")?,
        },
        until: row.try_get("until")?,
    }))
}

/// Go into the company `access` is for, for someone it was given to; false
/// when it does not last any more. It takes the password again, so that a
/// screen left open is not enough.
///
/// # Errors
///
/// Returns the database's error.
pub async fn enter(
    _reentered: &Reentered,
    session: &Session,
    staff: i64,
    access: Ulid,
) -> laravel::Result<Option<Visit>> {
    let Some(visit) = of(staff, access).await? else {
        return Ok(None);
    };
    security::record(security::Event::SupportEntered {
        staff,
        company: visit.company.id,
    })
    .await?;
    tenancy::visit(session, visit.company.id);
    session.put(SESSION, access);
    Ok(Some(visit))
}

/// Leave the company again; true when the session was in one.
pub fn leave(session: &Session) -> bool {
    let was = session.get::<Ulid>(SESSION).is_some();
    session.forget(SESSION);
    tenancy::end_visit(session);
    was
}

/// A page of a company that support access opens, and what it is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opened {
    /// As the Activity log keeps it (`src/activity_words.rs`).
    pub page: &'static str,
    pub about: Option<(&'static str, Ulid)>,
}

/// What support access opens: these pages and nothing else, so that a new
/// page stays closed until someone puts it here. None for what it does not.
#[must_use]
pub fn opens(method: &Method, path: &str) -> Option<Opened> {
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    let one = |subject: &'static str, id: &str, page: &'static str| {
        let id = id.parse::<Ulid>().ok()?;
        Some(Opened {
            page,
            about: Some((subject, id)),
        })
    };
    let list = |page: &'static str| Some(Opened { page, about: None });
    if *method == Method::POST {
        // Sent as a form, so that no address holds what was typed (D-204).
        return if parts == ["search"] {
            list("searched")
        } else {
            None
        };
    }
    if !method.is_safe() {
        return None;
    }
    match parts.as_slice() {
        ["folders"] => list("folders"),
        ["search"] => list("search"),
        ["contacts"] => list("contacts"),
        ["projects"] => list("projects"),
        ["documents", id] => one("document", id, "document"),
        // What is shown of a page is part of the Document's page.
        ["documents", id, "versions", _, "pages", _] => one("document", id, "document"),
        ["documents", id, "versions", _, "download"] => one("document", id, "download"),
        ["contacts", id] => one("contact", id, "contact"),
        ["contacts", id, "facts"] => one("contact", id, "facts"),
        ["projects", id] => one("project", id, "project"),
        ["projects", id, "facts"] => one("project", id, "facts"),
        _ => None,
    }
}

/// Write in the company's log that `staff` opens a page, before it is made:
/// without the entry there is no page.
///
/// # Errors
///
/// Returns the database's error.
pub async fn log_page(company: Ulid, staff: i64, opened: Opened) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        let event = Event::SupportOpened {
            page: opened.page,
            about: opened.about,
        };
        activity::record(tx, company, Some(staff), &event).await
    })
    .await
}

/// What someone of ours asks for.
#[derive(Clone, Copy, Debug)]
pub struct Asking<'a> {
    /// For an incident in which no admin can be reached: a second one of us
    /// approves it, for an hour.
    pub emergency: bool,
    pub ticket: &'a str,
    pub reason: &'a str,
    pub hours: i16,
    pub downloads: bool,
}

/// Ask to be let into `company`; its admins get an email, unless it is an
/// emergency, which they are told of once it is approved.
///
/// # Errors
///
/// Returns 404 for a company that does not work with us, a message when
/// there is one already, or the database's error.
pub async fn ask(company: Ulid, staff: i64, asking: Asking<'_>) -> laravel::Result<()> {
    if !on() {
        laravel::abort!(404);
    }
    let id = str::ulid();
    let Asking {
        emergency,
        ticket,
        reason,
        ..
    } = asking;
    let (kind, hours, downloads) = if emergency {
        ("emergency", 1, false)
    } else {
        ("asked", asking.hours, asking.downloads)
    };
    let told = tenancy::within(company, async |tx| {
        // Two at once by the same person: the second waits here and is told.
        let name: Option<String> = db::query!(
            tx,
            "SELECT name FROM companies WHERE id = {company} AND status = 'active' FOR UPDATE"
        )
        .scalar()
        .await?;
        let Some(name) = name else { laravel::abort!(404) };
        if leaving::since(tx, company).await?.is_some() {
            invalid!(reason => LEAVING);
        }
        let there: Option<bool> = db::query!(
            tx,
            "SELECT EXISTS (SELECT 1 FROM support_accesses
                            WHERE staff_id = {staff}
                              AND ((state = 'waiting' AND asked_at > now() - make_interval(hours => {HOURS_TO_ANSWER}::int))
                                   OR (state = 'open' AND ends_at > now())))"
        )
        .scalar()
        .await?;
        if there == Some(true) {
            invalid!(reason => ASKED_ALREADY);
        }
        db::query!(
            tx,
            "INSERT INTO support_accesses (company_id, id, kind, staff_id, ticket, reason, hours, wants_downloads)
             VALUES ({company}, {id}, {kind}, {staff}, {ticket}, {reason}, {hours}, {downloads})"
        )
        .insert()
        .await?;
        let event = Event::SupportAsked {
            access: id,
            emergency,
            ticket,
            reason,
            hours,
            downloads,
        };
        activity::record(tx, company, Some(staff), &event).await?;
        if emergency {
            return Ok(None);
        }
        Ok(Some((name, confidential::admins(tx).await?)))
    })
    .await?;
    security::record(security::Event::SupportAsked { staff, company }).await?;
    if let Some((company, admins)) = told {
        let url = format!("{}/support-access", laravel::config().app.url);
        for to in admins {
            let email = SupportAsked {
                name: to.name.clone(),
                company: company.clone(),
                ticket: ticket.to_owned(),
                reason: reason.to_owned(),
                hours,
                url: url.clone(),
            };
            send(&to, email).await;
        }
    }
    Ok(())
}

/// Queue `email`. What it tells of has happened, so a queue that fails does
/// not undo it; the page and the log say it too.
async fn send(to: &Recipient, email: impl Mailable + 'static) {
    let queued = mail::to((to.email.as_str(), to.name.as_str()))
        .queue(email)
        .await;
    if let Err(error) = queued {
        laravel::report(error);
    }
}

/// What an admin gives.
#[derive(Clone, Copy, Debug)]
pub struct Given<'a> {
    pub hours: i16,
    pub downloads: bool,
    /// Folders they manage; each opens with what is inside it, but for a
    /// Folder there with its own list of people.
    pub folders: &'a [Ulid],
}

/// An admin lets our staff in. Callers have checked `admin`.
///
/// # Errors
///
/// Returns 404 for a Folder they do not know, 403 for one they do not
/// manage, a message when the request is not waiting, or the database's error.
pub async fn approve(
    _reentered: &Reentered,
    company: Ulid,
    admin: i64,
    id: Ulid,
    given: Given<'_>,
) -> laravel::Result<()> {
    if !on() {
        laravel::abort!(404);
    }
    let Given {
        hours,
        downloads,
        folders,
    } = given;
    access::within(company, admin, async |tx, gate| {
        let asked = waiting(tx, id, false).await?;
        // The form offers no more than was asked for.
        let hours = hours.clamp(1, asked.hours);
        let downloads = downloads && asked.wants_downloads;
        for &folder in folders {
            gate.folder(tx, folder, Level::Manage).await?;
        }
        let chosen = activity::listed(folders);
        db::query!(
            tx,
            "WITH RECURSIVE opened AS (
                 SELECT f.id, f.acl_folder_id, f.confidential FROM folders f
                 WHERE f.id = ANY (string_to_array({chosen}, ','))
                 UNION
                 SELECT i.id, i.acl_folder_id, i.confidential
                 FROM folders i JOIN opened o ON i.parent_id = o.id AND i.acl_folder_id = o.acl_folder_id
             )
             INSERT INTO support_access_folders (company_id, access_id, folder_id, acl_folder_id, confidential)
             SELECT {company}, {id}, o.id, o.acl_folder_id, o.confidential FROM opened o"
        )
        .insert()
        .await?;
        open(tx, id, admin, (hours, downloads)).await?;
        let event = Event::SupportApproved {
            access: id,
            staff: asked.staff_id,
            hours,
            downloads,
            folders,
        };
        activity::record(tx, company, Some(admin), &event).await
    })
    .await?;
    security::record(security::Event::SupportApproved { admin, company }).await
}

async fn open(
    tx: &mut Transaction<'_>,
    id: Ulid,
    by: i64,
    (hours, downloads): (i16, bool),
) -> laravel::Result<()> {
    db::query!(
        tx,
        "UPDATE support_accesses
         SET state = 'open', decided_by = {by}, downloads = {downloads},
             ends_at = now() + make_interval(hours => {hours}::int)
         WHERE id = {id}"
    )
    .update()
    .await?;
    Ok(())
}

#[derive(db::FromRow)]
struct Waiting {
    staff_id: i64,
    ticket: String,
    reason: String,
    hours: i16,
    wants_downloads: bool,
}

/// The request `id` while it waits for an answer, held until the commit.
async fn waiting(tx: &mut Transaction<'_>, id: Ulid, emergency: bool) -> laravel::Result<Waiting> {
    let kind = if emergency { "emergency" } else { "asked" };
    let row = db::query!(
        tx,
        "SELECT staff_id, ticket, reason, hours, wants_downloads,
                state = 'waiting' AND asked_at > now() - make_interval(hours => {HOURS_TO_ANSWER}::int) AS waits
         FROM support_accesses WHERE id = {id} AND kind = {kind} FOR UPDATE"
    )
    .select_one()
    .await?;
    let Some(row) = row else { laravel::abort!(404) };
    if !row.try_get::<bool>("waits")? {
        invalid!(support => OVER);
    }
    Ok(Waiting {
        staff_id: row.try_get("staff_id")?,
        ticket: row.try_get("ticket")?,
        reason: row.try_get("reason")?,
        hours: row.try_get("hours")?,
        wants_downloads: row.try_get("wants_downloads")?,
    })
}

/// An admin says no. Callers have checked `admin`.
///
/// # Errors
///
/// Returns 404 for none such, a message when it is not waiting, or the
/// database's error.
pub async fn refuse(company: Ulid, admin: i64, id: Ulid) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        let asked = waiting(tx, id, false).await?;
        db::query!(
            tx,
            "UPDATE support_accesses SET state = 'refused', decided_by = {admin} WHERE id = {id}"
        )
        .update()
        .await?;
        let event = Event::SupportRefused {
            access: id,
            staff: asked.staff_id,
        };
        activity::record(tx, company, Some(admin), &event).await
    })
    .await
}

/// Who ends it.
#[derive(Clone, Copy, Debug)]
pub enum By {
    /// An admin of the company, checked by the caller.
    Admin(i64),
    /// The one of our staff it is for: a request is withdrawn by this too.
    Staff(i64),
}

/// End access that lasts, or withdraw a request that waits.
///
/// # Errors
///
/// Returns 404 for none such, and for our staff for someone else's, or the
/// database's error.
pub async fn end(company: Ulid, id: Ulid, by: By) -> laravel::Result<()> {
    let (actor, only) = match by {
        By::Admin(admin) => (admin, None),
        By::Staff(staff) => (staff, Some(staff)),
    };
    let ended = tenancy::within(company, async |tx| {
        let row = db::query!(
            tx,
            "SELECT staff_id, state FROM support_accesses
             WHERE id = {id} AND ({only}::bigint IS NULL OR staff_id = {only}) FOR UPDATE"
        )
        .select_one()
        .await?;
        let Some(row) = row else { laravel::abort!(404) };
        let (staff, state): (i64, String) = (row.try_get("staff_id")?, row.try_get("state")?);
        let (to, event) = match (state.as_str(), only) {
            ("open", _) => ("ended", Event::SupportEnded { access: id, staff }),
            ("waiting", Some(_)) => ("withdrawn", Event::SupportWithdrawn { access: id }),
            // Pressed twice, or a page from before.
            _ => return Ok(false),
        };
        db::query!(
            tx,
            "UPDATE support_accesses SET state = {to}, ended_by = {actor} WHERE id = {id}"
        )
        .update()
        .await?;
        activity::record(tx, company, Some(actor), &event).await?;
        Ok(to == "ended")
    })
    .await?;
    if ended {
        security::record(security::Event::SupportEnded { by: actor, company }).await?;
    }
    Ok(())
}

/// A second one of our staff lets the first in without an admin (D-057): for
/// an hour, to every Folder that is not Confidential. Every admin is told at
/// once; the caller has us alerted.
///
/// # Errors
///
/// Returns 403 for the one who asked, 404 for none such, a message when it is
/// not waiting, or the database's error.
pub async fn second(
    _reentered: &Reentered,
    company: Ulid,
    staff: i64,
    id: Ulid,
) -> laravel::Result<()> {
    if !on() {
        laravel::abort!(404);
    }
    let (asked, name, admins) = tenancy::within(company, async |tx| {
        let asked = waiting(tx, id, true).await?;
        if asked.staff_id == staff {
            laravel::abort!(403, "Someone else of our staff has to approve this.");
        }
        db::query!(
            tx,
            "INSERT INTO support_access_folders (company_id, access_id, folder_id, acl_folder_id, confidential)
             SELECT f.company_id, {id}, f.id, f.acl_folder_id, false FROM folders f WHERE NOT f.confidential"
        )
        .insert()
        .await?;
        open(tx, id, staff, (1, false)).await?;
        let event = Event::SupportEmergency {
            access: id,
            staff: asked.staff_id,
            ticket: &asked.ticket,
            reason: &asked.reason,
        };
        activity::record(tx, company, Some(staff), &event).await?;
        let name: Option<String> =
            db::query!(tx, "SELECT name FROM companies WHERE id = {company}")
                .scalar()
                .await?;
        Ok((asked, name.unwrap_or_default(), confidential::admins(tx).await?))
    })
    .await?;
    let at = manila(laravel::now().timestamp().as_second());
    let url = format!("{}/support-access", laravel::config().app.url);
    for to in admins {
        let email = SupportEmergency {
            name: to.name.clone(),
            company: name.clone(),
            ticket: asked.ticket.clone(),
            reason: asked.reason.clone(),
            at: at.clone(),
            url: url.clone(),
        };
        send(&to, email).await;
    }
    security::record(security::Event::SupportEmergency {
        staff,
        of: asked.staff_id,
        company,
    })
    .await
}

/// One request and what became of it, for either page.
#[derive(Debug, Serialize)]
pub struct Listed {
    pub id: Ulid,
    /// The company, for our staff.
    pub company_id: Ulid,
    pub company: String,
    pub emergency: bool,
    pub staff: String,
    pub ticket: String,
    pub reason: String,
    pub hours: i16,
    pub wants_downloads: bool,
    pub downloads: bool,
    /// `waiting`, `open`, `refused`, `withdrawn`, `ended`, or by the clock
    /// `unanswered` and `over`.
    pub state: String,
    pub asked_at: String,
    pub ends_at: Option<String>,
    pub ended_at: Option<String>,
    /// Who decided: an admin, or for an emergency a second one of us.
    pub decided_by: Option<String>,
    /// The reader asked for this one.
    pub own: bool,
    /// The Folders it opens that the reader can open, those chosen alone.
    pub folders: Vec<String>,
}

#[derive(db::FromRow)]
struct ListedRow {
    id: Ulid,
    company_id: Ulid,
    company: String,
    emergency: bool,
    staff: String,
    ticket: String,
    reason: String,
    hours: i16,
    wants_downloads: bool,
    downloads: bool,
    state: String,
    asked_at: String,
    ends_at: Option<String>,
    ended_at: Option<String>,
    decided_by: Option<String>,
    own: bool,
}

impl ListedRow {
    fn listed(self, folders: Vec<String>) -> Listed {
        Listed {
            id: self.id,
            company_id: self.company_id,
            company: self.company,
            emergency: self.emergency,
            staff: self.staff,
            ticket: self.ticket,
            reason: self.reason,
            hours: self.hours,
            wants_downloads: self.wants_downloads,
            downloads: self.downloads,
            state: self.state,
            asked_at: self.asked_at,
            ends_at: self.ends_at,
            ended_at: self.ended_at,
            decided_by: self.decided_by,
            own: self.own,
            folders,
        }
    }
}

/// What the company was asked and what it gave, the newest first, for an
/// admin of it, with the Folders they manage to choose from.
///
/// # Errors
///
/// Returns the database's error.
pub async fn of_company(company: Ulid, admin: i64) -> laravel::Result<(Vec<Listed>, Vec<Seen>)> {
    tenancy::within(company, async |tx| {
        let rows = db::query!(
            tx,
            "SELECT a.id, a.company_id, '' AS company, a.kind = 'emergency' AS emergency, a.staff_name AS staff,
                    a.ticket, a.reason, a.hours, a.wants_downloads, a.downloads,
                    CASE WHEN a.state = 'waiting' AND a.asked_at <= now() - make_interval(hours => {HOURS_TO_ANSWER}::int) THEN 'unanswered'
                         WHEN a.state = 'open' AND a.ends_at <= now() THEN 'over' ELSE a.state END AS state,
                    to_char(a.asked_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS asked_at,
                    to_char(a.ends_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ends_at,
                    to_char(a.ended_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ended_at,
                    coalesce(a.second_name, u.name) AS decided_by, false AS own
             FROM support_accesses a LEFT JOIN users u ON u.id = a.decided_by
             ORDER BY a.asked_at DESC, a.id DESC
             LIMIT {LISTED}"
        )
        .select_as::<ListedRow>()
        .await?;
        // The highest of each: what is inside comes with it.
        let opened = db::query!(
            tx,
            "SELECT s.access_id, s.folder_id FROM support_access_folders s
             JOIN folders f ON f.id = s.folder_id
             WHERE NOT EXISTS (SELECT 1 FROM support_access_folders p
                               WHERE p.access_id = s.access_id AND p.folder_id = f.parent_id)"
        )
        .select()
        .await?;
        let opened: Vec<(Ulid, Ulid)> = opened
            .iter()
            .map(|row| Ok((row.try_get("access_id")?, row.try_get("folder_id")?)))
            .collect::<laravel::Result<_>>()?;
        let seen = access::folders(tx, admin, Level::View).await?;
        let listed = rows
            .into_iter()
            .map(|row| {
                let folders = seen
                    .iter()
                    .filter(|folder| opened.contains(&(row.id, folder.id)))
                    .map(|folder| folder.path.clone())
                    .collect();
                row.listed(folders)
            })
            .collect();
        let managed = seen
            .into_iter()
            .filter(|folder| folder.level == Level::Manage)
            .collect();
        Ok((listed, managed))
    })
    .await
}

/// The companies our staff can ask, by name.
///
/// # Errors
///
/// Returns the database's error.
pub async fn companies() -> laravel::Result<Vec<Named>> {
    let rows = db::query!(
        "SELECT id, name FROM console_companies()
         WHERE status = 'active' AND leaving_at IS NULL ORDER BY lower(name), id"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            Ok(Named {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
            })
        })
        .collect()
}

/// Every request of the last 30 days, the newest first, for our staff.
///
/// # Errors
///
/// Returns the database's error.
pub async fn all(staff: i64) -> laravel::Result<Vec<Listed>> {
    let rows = db::query!(
        "SELECT (s.access).id, (s.access).company_id, s.company, (s.access).kind = 'emergency' AS emergency,
                (s.access).staff_name AS staff, (s.access).ticket, (s.access).reason, (s.access).hours,
                (s.access).wants_downloads, (s.access).downloads,
                CASE WHEN (s.access).state = 'waiting' AND (s.access).asked_at <= now() - make_interval(hours => {HOURS_TO_ANSWER}::int) THEN 'unanswered'
                     WHEN (s.access).state = 'open' AND (s.access).ends_at <= now() THEN 'over' ELSE (s.access).state END AS state,
                to_char((s.access).asked_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS asked_at,
                to_char((s.access).ends_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ends_at,
                to_char((s.access).ended_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ended_at,
                (s.access).second_name AS decided_by, (s.access).staff_id = {staff} AS own
         FROM console_support() s
         ORDER BY (s.access).asked_at DESC, (s.access).id DESC"
    )
    .select_as::<ListedRow>()
    .await?;
    Ok(rows.into_iter().map(|row| row.listed(Vec::new())).collect())
}

/// Whether someone of ours is in a company without an admin having let them
/// in: what we are alerted of for as long as it lasts.
///
/// # Errors
///
/// Returns the database's error.
pub async fn emergency_now() -> laravel::Result<bool> {
    let there: Option<bool> = db::query!(
        "SELECT EXISTS (SELECT 1 FROM console_support() s
                        WHERE (s.access).kind = 'emergency' AND (s.access).state = 'open' AND (s.access).ends_at > now())"
    )
    .scalar()
    .await?;
    Ok(there == Some(true))
}

/// The names of those of ours who asked to be let into the open
/// transaction's company, or let someone in: the ones it is told (D-234).
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn names(tx: &mut Transaction<'_>) -> laravel::Result<Vec<(i64, String)>> {
    let rows = db::query!(
        tx,
        "SELECT staff_id AS id, staff_name AS name FROM support_accesses
         UNION SELECT decided_by, second_name FROM support_accesses WHERE second_name IS NOT NULL"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| Ok((row.try_get("id")?, row.try_get("name")?)))
        .collect()
}
