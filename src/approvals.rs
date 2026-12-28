//! Approval chains (W10.1, D-233): who has to approve a Version, step after
//! step, before it becomes Official.
//!
//! - Admins keep the steps of a Document type; each is a role or a person.
//!   A type without steps is as it always was.
//! - Asking for the approval of a Version takes the steps over as they are at
//!   that moment. What is approved is that very Version, whose file never
//!   changes.
//! - Being named in a step gives nobody access: it counts for whoever it
//!   names who can see the Draft, which takes Contribute on the Folder.
//!   Whoever asked does not approve, and nobody approves two steps.
//! - Nothing becomes Official by itself: whoever manages the Folder marks it
//!   ([`crate::versions::mark_official`]), or does so without approval and
//!   says why. The database refuses every other way.
//!
//! Every change here first holds the states of the Document's Versions, as
//! marking one Official does, so all of it takes turns.

use std::collections::{BTreeMap, HashMap};

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::{Value as Json, json};

use crate::access::{self, Level};
use crate::activity::{self, Event};
use crate::activity_words::Who;
use crate::document_types;
use crate::tenancy;
use crate::versions::{self, State};

/// The most steps a type has.
pub const MOST_STEPS: usize = 5;
/// The most the Requests page shows.
const SHOWN: i64 = 200;

pub const TOO_MANY: &str = "Keep this to 5 steps.";
pub const NOT_OFFERED: &str = "Choose a role or a person from the list for each step.";
pub const TWICE: &str = "Nobody approves two steps, so choose each person once.";
pub const NOT_NEEDED: &str = "This Document type needs no approval.";
pub const ALREADY_ASKED: &str = "This Version is waiting for approval already.";
pub const ALREADY_APPROVED: &str = "This Version is approved already.";
pub const NOT_OPEN: &str = "This Version is not waiting for approval any more.";
pub const NOT_THEIR_TURN: &str = "It is not your turn to approve this Version.";
pub const NOT_THEIRS: &str =
    "Only whoever asked, or someone who manages the Folder, can cancel it.";

/// A step of a type, by what it names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Step {
    /// `role:<id>` or `person:<id>`, as the form sends it back.
    pub who: String,
    pub name: String,
    /// The person does not work here any more, so nobody can take this step.
    pub gone: bool,
    #[serde(skip)]
    names: Named,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Named {
    Role(Ulid),
    Person(i64),
}

impl Named {
    fn read(typed: &str) -> Option<Self> {
        let (kind, id) = typed.trim().split_once(':')?;
        match kind {
            "role" => id.parse().ok().map(Self::Role),
            "person" => id.parse().ok().map(Self::Person),
            _ => None,
        }
    }

    const fn columns(self) -> (Option<Ulid>, Option<i64>) {
        match self {
            Self::Role(role) => (Some(role), None),
            Self::Person(person) => (None, Some(person)),
        }
    }
}

impl Step {
    /// As an entry of the Activity log keeps it: a person by id alone.
    fn logged(&self) -> Json {
        match self.names {
            Named::Role(_) => json!({ "role": self.name }),
            Named::Person(person) => json!({ "user_id": person }),
        }
    }
}

#[derive(db::FromRow)]
struct StepRow {
    type_id: Ulid,
    role_id: Option<Ulid>,
    user_id: Option<i64>,
    name: String,
    gone: bool,
}

impl StepRow {
    fn step(self) -> laravel::Result<Step> {
        let (who, names) = match (self.role_id, self.user_id) {
            (Some(role), None) => (format!("role:{role}"), Named::Role(role)),
            (None, Some(person)) => (format!("person:{person}"), Named::Person(person)),
            _ => return Err(laravel::Error::msg("a step names a role or a person")),
        };
        Ok(Step {
            who,
            name: self.name,
            gone: self.gone,
            names,
        })
    }
}

/// The steps of every type of the company of `tx` that has some, or of the
/// type `only`.
///
/// # Errors
///
/// Returns the database's error.
pub async fn steps(
    tx: &mut Transaction<'_>,
    only: Option<Ulid>,
) -> laravel::Result<BTreeMap<Ulid, Vec<Step>>> {
    let rows = db::query!(
        tx,
        "SELECT s.type_id, s.role_id, s.user_id, coalesce(r.name, u.name) AS name,
                s.user_id IS NOT NULL AND m.deactivated_at IS NOT NULL AS gone
         FROM document_type_steps s
         LEFT JOIN roles r ON r.company_id = s.company_id AND r.id = s.role_id
         LEFT JOIN memberships m ON m.company_id = s.company_id AND m.user_id = s.user_id
         LEFT JOIN users u ON u.id = m.user_id
         WHERE s.type_id = coalesce({only}, s.type_id)
         ORDER BY s.type_id, s.position"
    )
    .select_as::<StepRow>()
    .await?;
    let mut by_type: BTreeMap<Ulid, Vec<Step>> = BTreeMap::new();
    for row in rows {
        let document_type = row.type_id;
        by_type.entry(document_type).or_default().push(row.step()?);
    }
    Ok(by_type)
}

/// One a step can name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Choice {
    /// As [`Step::who`].
    pub who: String,
    pub name: String,
    /// Of a person whose name someone else has too.
    pub email: Option<String>,
}

/// What a step can name: every role, and everyone who works here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Choices {
    pub roles: Vec<Choice>,
    pub people: Vec<Choice>,
}

/// The roles and people of the company of `tx`, for its admins.
///
/// # Errors
///
/// Returns the database's error.
pub async fn choices(tx: &mut Transaction<'_>) -> laravel::Result<Choices> {
    let roles = db::query!(
        tx,
        "SELECT 'role:' || id AS who, name, NULL::text AS email FROM roles ORDER BY lower(name), id"
    )
    .select_as::<Choice>()
    .await?;
    let people = db::query!(
        tx,
        "SELECT 'person:' || u.id AS who, u.name,
                CASE WHEN count(*) OVER (PARTITION BY lower(u.name)) > 1 THEN u.email END AS email
         FROM memberships m JOIN users u ON u.id = m.user_id
         WHERE m.deactivated_at IS NULL
         ORDER BY lower(u.name), u.id"
    )
    .select_as::<Choice>()
    .await?;
    Ok(Choices { roles, people })
}

/// Give `document_type` these steps, in this order; none for no approval.
/// What was asked for before keeps the steps it was asked with.
///
/// # Errors
///
/// 404 for a type the company does not have; a form error under `steps` for
/// more than five, for one that is not on the list, or for a person named
/// twice; or the database's error.
pub async fn set_steps(
    company: Ulid,
    actor: i64,
    document_type: Ulid,
    wanted: &[String],
) -> laravel::Result<()> {
    if wanted.len() > MOST_STEPS {
        invalid!(steps => TOO_MANY);
    }
    tenancy::within(company, async |tx| {
        // Held, so that nothing becomes Official under the change.
        document_types::one(tx, document_type).await?;
        let old = of_type(tx, document_type).await?;
        if old.iter().map(|step| &step.who).eq(wanted.iter()) {
            return Ok(());
        }
        let Choices { roles, people } = choices(tx).await?;
        for (index, who) in wanted.iter().enumerate() {
            let known = roles.iter().chain(&people).any(|one| one.who == *who);
            let Some(named) = Named::read(who).filter(|_| known) else {
                invalid!(steps => NOT_OFFERED);
            };
            if matches!(named, Named::Person(_)) && wanted[..index].contains(who) {
                invalid!(steps => TWICE);
            }
        }
        db::query!(
            tx,
            "DELETE FROM document_type_steps WHERE type_id = {document_type}"
        )
        .delete()
        .await?;
        for (position, named) in (1_i32..).zip(wanted.iter().filter_map(|who| Named::read(who))) {
            let (role, person) = named.columns();
            db::query!(
                tx,
                "INSERT INTO document_type_steps (company_id, type_id, position, role_id, user_id)
                 VALUES ({company}, {document_type}, {position}, {role}, {person})"
            )
            .insert()
            .await?;
        }
        let logged = |steps: Vec<Step>| steps.iter().map(Step::logged).collect::<Vec<_>>();
        let new = of_type(tx, document_type).await?;
        let event = Event::TypeStepsChanged {
            document_type,
            old: logged(old),
            new: logged(new),
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

async fn of_type(tx: &mut Transaction<'_>, document_type: Ulid) -> laravel::Result<Vec<Step>> {
    Ok(steps(tx, Some(document_type))
        .await?
        .remove(&document_type)
        .unwrap_or_default())
}

/// Whether `version`, of a Document of type `document_type`, needs approval
/// that it does not have. The type is held as it is until the transaction
/// ends.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn lacks_approval(
    tx: &mut Transaction<'_>,
    document_type: Option<Ulid>,
    version: Ulid,
) -> laravel::Result<bool> {
    let Some(document_type) = document_type else {
        return Ok(false);
    };
    document_types::keep(tx, document_type).await?;
    let lacks: Option<bool> = db::query!(
        tx,
        "SELECT EXISTS (SELECT 1 FROM document_type_steps WHERE type_id = {document_type})
            AND NOT EXISTS (SELECT 1 FROM approvals
                            WHERE version_id = {version} AND document_type_id = {document_type}
                              AND state = 'approved')"
    )
    .scalar()
    .await?;
    Ok(lacks == Some(true))
}

#[derive(db::FromRow)]
struct OpenRow {
    id: Ulid,
    asked_by: i64,
    /// The step whose turn it is, of so many.
    step: i32,
    steps: i32,
}

async fn open(tx: &mut Transaction<'_>, version: Ulid) -> laravel::Result<Option<OpenRow>> {
    let mut rows = db::query!(
        tx,
        "SELECT a.id, a.asked_by, min(s.position) FILTER (WHERE s.decided_at IS NULL) AS step,
                count(*)::integer AS steps
         FROM approvals a
         JOIN approval_steps s ON s.company_id = a.company_id AND s.approval_id = a.id
         WHERE a.version_id = {version} AND a.state = 'open'
         GROUP BY a.id, a.asked_by"
    )
    .select_as::<OpenRow>()
    .await?;
    Ok(rows.pop())
}

/// Ask for the approval of `version`: a Draft, or one to be made Official
/// again. Whoever the first step names is told. Returns the Document.
///
/// # Errors
///
/// 404 when the person cannot open the Document or the Version is in Trash,
/// 403 without Contribute on its Folder; a form error under `version` when
/// the type needs no approval, for the Official Version, for one that waits
/// or is approved already, or when nobody could take one of the steps; or
/// the database's error.
pub async fn ask(company: Ulid, actor: i64, version: Ulid) -> laravel::Result<Ulid> {
    access::within(company, actor, async |tx, gate| {
        let document = versions::document_of(tx, version, false).await?;
        gate.document(tx, document, Level::Contribute).await?;
        let (number, state) = versions::hold_outside_trash(tx, document, version).await?;
        if state == State::Official {
            invalid!(version => versions::ALREADY_OFFICIAL);
        }
        let Some(document_type) = gate.type_of(tx, document).await? else {
            invalid!(version => NOT_NEEDED);
        };
        // Its steps stay as they are until this is done.
        document_types::keep(tx, document_type).await?;
        let steps = of_type(tx, document_type).await?;
        if steps.is_empty() {
            invalid!(version => NOT_NEEDED);
        }
        if open(tx, version).await?.is_some() {
            invalid!(version => ALREADY_ASKED);
        }
        if !lacks_approval(tx, Some(document_type), version).await? {
            invalid!(version => ALREADY_APPROVED);
        }
        for (place, step) in (1..).zip(&steps) {
            let (role, person) = step.names.columns();
            if !someone_can(tx, document, (role, person), &[actor]).await? {
                let message = format!(
                    "Nobody can approve step {place} ({}): it takes someone else who contributes to this Folder.",
                    step.name
                );
                invalid!(version => message);
            }
        }
        let id = str::ulid();
        db::query!(
            tx,
            "INSERT INTO approvals (company_id, id, version_id, document_type_id, asked_by)
             VALUES ({company}, {id}, {version}, {document_type}, {actor})"
        )
        .insert()
        .await?;
        db::query!(
            tx,
            "INSERT INTO approval_steps (company_id, approval_id, position, role_id, user_id)
             SELECT company_id, {id}, position, role_id, user_id FROM document_type_steps
             WHERE type_id = {document_type}"
        )
        .insert()
        .await?;
        let event = Event::ApprovalAsked { version, number };
        activity::record(tx, company, Some(actor), &event).await?;
        Ok(document)
    })
    .await
}

/// Whether someone whom a step names contributes to the Folder of
/// `document`, but for those of `but`.
async fn someone_can(
    tx: &mut Transaction<'_>,
    document: Ulid,
    (role, person): (Option<Ulid>, Option<i64>),
    but: &[i64],
) -> laravel::Result<bool> {
    let named: Vec<i64> = db::query!(
        tx,
        "SELECT user_id FROM memberships
         WHERE deactivated_at IS NULL AND (user_id = {person} OR role_id = {role})"
    )
    .select_as::<(i64,)>()
    .await?
    .into_iter()
    .map(|(id,)| id)
    .filter(|id| !but.contains(id))
    .collect();
    let can = access::holding(tx, document, Some(&named), Level::Contribute).await?;
    Ok(!can.is_empty())
}

/// What the person whose turn it is says to a Version.
#[derive(Clone, Copy, Debug)]
pub enum Answer<'a> {
    Approve,
    /// With the reason.
    Reject(&'a str),
}

/// Approve `version`, or reject it with a reason, for the step whose turn it
/// is. After the last step it is approved. Returns the Document.
///
/// # Errors
///
/// 404 when the person cannot open the Document or the Version is in Trash,
/// 403 without Contribute on its Folder or when it is not their turn; a form
/// error under `version` when it does not wait for approval any more; or the
/// database's error.
pub async fn answer(
    company: Ulid,
    actor: i64,
    version: Ulid,
    answer: Answer<'_>,
) -> laravel::Result<Ulid> {
    access::within(company, actor, async |tx, gate| {
        let document = versions::document_of(tx, version, false).await?;
        gate.document(tx, document, Level::Contribute).await?;
        let (number, _) = versions::hold_outside_trash(tx, document, version).await?;
        let Some(open) = open(tx, version).await? else {
            invalid!(version => NOT_OPEN);
        };
        let theirs: Option<bool> = db::query!(
            tx,
            "SELECT EXISTS (SELECT 1 FROM approvals_for({actor}) WHERE approval_id = {open.id})"
        )
        .scalar()
        .await?;
        if theirs != Some(true) {
            laravel::abort!(403, NOT_THEIR_TURN)
        }
        let event = match answer {
            Answer::Approve => {
                db::query!(
                    tx,
                    "UPDATE approval_steps SET decided_by = {actor}, decided_at = now()
                     WHERE approval_id = {open.id} AND position = {open.step}"
                )
                .update()
                .await?;
                if open.step == open.steps {
                    end(tx, open.id, "approved", actor).await?;
                }
                Event::VersionApproved {
                    version,
                    number,
                    step: open.step,
                    steps: open.steps,
                }
            }
            Answer::Reject(reason) => {
                end(tx, open.id, "rejected", actor).await?;
                Event::ApprovalRejected {
                    version,
                    number,
                    reason,
                }
            }
        };
        activity::record(tx, company, Some(actor), &event).await?;
        Ok(document)
    })
    .await
}

async fn end(tx: &mut Transaction<'_>, id: Ulid, state: &str, actor: i64) -> laravel::Result<()> {
    db::query!(
        tx,
        "UPDATE approvals SET state = {state}, ended_by = {actor}, ended_at = now() WHERE id = {id}"
    )
    .update()
    .await?;
    Ok(())
}

/// Stop asking for the approval of `version`. Returns the Document.
///
/// # Errors
///
/// 404 when the person cannot open the Document or the Version is in Trash,
/// 403 without Contribute on its Folder, and for whoever did not ask unless
/// they manage it; a form error under `version` when it does not wait any
/// more; or the database's error.
pub async fn cancel(company: Ulid, actor: i64, version: Ulid) -> laravel::Result<Ulid> {
    access::within(company, actor, async |tx, gate| {
        let document = versions::document_of(tx, version, false).await?;
        let folder = gate.document(tx, document, Level::Contribute).await?;
        versions::hold_outside_trash(tx, document, version).await?;
        let Some(open) = open(tx, version).await? else {
            invalid!(version => NOT_OPEN);
        };
        let level = gate.folder(tx, folder, Level::Contribute).await?;
        if open.asked_by != actor && level < Level::Manage {
            laravel::abort!(403, NOT_THEIRS)
        }
        stop(tx, company, actor, version).await?;
        Ok(document)
    })
    .await
}

/// End what waits for the approval of `version`, if anything does: it is
/// Official without it now, or its Document has another type, whose steps
/// are others. The caller holds the Version's state.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn stop(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    version: Ulid,
) -> laravel::Result<()> {
    let Some(open) = open(tx, version).await? else {
        return Ok(());
    };
    end(tx, open.id, "cancelled", actor).await?;
    let number: Option<i32> = db::query!(tx, "SELECT number FROM versions WHERE id = {version}")
        .scalar()
        .await?;
    let number = number.ok_or_else(|| laravel::Error::msg("the Version has no number"))?;
    let event = Event::ApprovalCancelled { version, number };
    activity::record(tx, company, Some(actor), &event).await
}

/// [`stop`] for every Version of `document`, whose type changes.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn stop_all(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    document: Ulid,
) -> laravel::Result<()> {
    // Held as every change of an approval holds them.
    versions::hold_all(tx, document).await?;
    let waiting = db::query!(
        tx,
        "SELECT a.version_id FROM approvals a
         JOIN versions v ON v.company_id = a.company_id AND v.id = a.version_id
         WHERE v.document_id = {document} AND a.state = 'open'
         ORDER BY v.number"
    )
    .select()
    .await?;
    for row in waiting {
        stop(tx, company, actor, row.try_get("version_id")?).await?;
    }
    Ok(())
}

/// How the approval of a Version stands: the last one asked for, for the type
/// its Document has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Approval {
    /// `open`, `approved`, `rejected` or `cancelled`.
    pub state: String,
    pub asked_by: Who,
    /// In UTC.
    pub asked_at: String,
    pub ended_by: Option<Who>,
    pub ended_at: Option<String>,
    /// Why it was rejected.
    pub reason: Option<String>,
    pub steps: Vec<Taken>,
    /// Nobody can take the step whose turn it is, as things are now.
    pub stuck: bool,
}

/// A step of an approval.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Taken {
    /// Who can take it; none for a role that was deleted.
    pub name: Option<String>,
    pub by: Option<Who>,
    pub at: Option<String>,
}

/// What a Document's page needs of it, for someone who contributes.
#[derive(Debug, Default)]
pub(crate) struct OnDocument {
    /// Its type has steps.
    pub needed: bool,
    pub approvals: HashMap<Ulid, Approval>,
    /// The Versions whose approval is this person's turn.
    pub theirs: Vec<Ulid>,
    /// Those they asked for, of what is open.
    pub asked: Vec<Ulid>,
}

#[derive(db::FromRow)]
struct ShownRow {
    id: Ulid,
    version_id: Ulid,
    state: String,
    asked_by: i64,
    asker: Option<String>,
    asked_at: String,
    ended_by: Option<i64>,
    ender: Option<String>,
    ended_at: Option<String>,
    reason: Option<String>,
    theirs: bool,
}

#[derive(db::FromRow)]
struct TakenRow {
    approval_id: Ulid,
    role_id: Option<Ulid>,
    user_id: Option<i64>,
    name: Option<String>,
    decided_by: Option<i64>,
    decider: Option<String>,
    decided_at: Option<String>,
}

/// The approvals of the Versions of `document`, whose type is
/// `document_type`, for `actor`, who contributes to its Folder: the caller
/// has checked that.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn of_document(
    tx: &mut Transaction<'_>,
    actor: i64,
    document: Ulid,
    document_type: Ulid,
) -> laravel::Result<OnDocument> {
    let needed: Option<bool> = db::query!(
        tx,
        "SELECT EXISTS (SELECT 1 FROM document_type_steps WHERE type_id = {document_type})"
    )
    .scalar()
    .await?;
    let rows = db::query!(
        tx,
        "SELECT DISTINCT ON (a.version_id) a.id, a.version_id, a.state, a.asked_by, u.name AS asker,
                to_char(a.asked_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS asked_at,
                a.ended_by, e.name AS ender,
                to_char(a.ended_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ended_at,
                -- It is in the Activity log alone, where it can be erased.
                CASE a.state WHEN 'rejected' THEN (
                    SELECT p.payload ->> 'reason' FROM activity_log l
                    JOIN activity_payloads p ON p.company_id = l.company_id AND p.entry_id = l.id
                    WHERE l.company_id = a.company_id AND l.subject_type = 'version' AND l.subject_id = a.version_id
                      AND l.action = 'version.approval_rejected'
                    ORDER BY l.occurred_at DESC, l.id DESC LIMIT 1) END AS reason,
                a.id IN (SELECT approval_id FROM approvals_for({actor})) AS theirs
         FROM approvals a
         JOIN versions v ON v.company_id = a.company_id AND v.id = a.version_id
         LEFT JOIN users u ON u.id = a.asked_by
         LEFT JOIN users e ON e.id = a.ended_by
         WHERE v.document_id = {document} AND a.document_type_id = {document_type}
         ORDER BY a.version_id, a.asked_at DESC, a.id DESC"
    )
    .select_as::<ShownRow>()
    .await?;
    let mut shown = OnDocument {
        needed: needed == Some(true),
        ..OnDocument::default()
    };
    if rows.is_empty() {
        return Ok(shown);
    }
    let ids: Vec<Ulid> = rows.iter().map(|row| row.id).collect();
    let ids = activity::listed(&ids);
    let taken = db::query!(
        tx,
        "SELECT s.approval_id, s.role_id, s.user_id, coalesce(r.name, p.name) AS name,
                s.decided_by, d.name AS decider,
                to_char(s.decided_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS decided_at
         FROM approval_steps s
         LEFT JOIN roles r ON r.company_id = s.company_id AND r.id = s.role_id
         LEFT JOIN users p ON p.id = s.user_id
         LEFT JOIN users d ON d.id = s.decided_by
         WHERE s.approval_id = ANY (string_to_array({ids}, ','))
         ORDER BY s.approval_id, s.position"
    )
    .select_as::<TakenRow>()
    .await?;
    for row in rows {
        let steps: Vec<&TakenRow> = taken
            .iter()
            .filter(|step| step.approval_id == row.id)
            .collect();
        let mut stuck = false;
        if row.state == "open" {
            if let Some(turn) = steps.iter().find(|step| step.decided_by.is_none()) {
                let mut but: Vec<i64> = steps.iter().filter_map(|step| step.decided_by).collect();
                but.push(row.asked_by);
                stuck = !someone_can(tx, document, (turn.role_id, turn.user_id), &but).await?;
            }
            if row.asked_by == actor {
                shown.asked.push(row.version_id);
            }
            if row.theirs {
                shown.theirs.push(row.version_id);
            }
        }
        let approval = Approval {
            state: row.state,
            asked_by: Who::new(Some(row.asked_by), row.asker),
            asked_at: row.asked_at,
            ended_by: row.ended_by.map(|by| Who::new(Some(by), row.ender)),
            ended_at: row.ended_at,
            reason: row.reason,
            steps: steps
                .into_iter()
                .map(|step| Taken {
                    name: step.name.clone(),
                    by: step
                        .decided_by
                        .map(|by| Who::new(Some(by), step.decider.clone())),
                    at: step.decided_at.clone(),
                })
                .collect(),
            stuck,
        };
        shown.approvals.insert(row.version_id, approval);
    }
    Ok(shown)
}

/// The Versions that wait for `user` to approve them, the longest first, for
/// the Requests page.
///
/// # Errors
///
/// Returns the database's error.
pub async fn waiting_for(company: Ulid, user: i64) -> laravel::Result<Vec<access::ToApprove>> {
    tenancy::within(company, async |tx| {
        access::to_approve(tx, user, SHOWN).await
    })
    .await
}

/// Whoever can take the step whose turn it is for `version`, to be told.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn whose_turn(
    tx: &mut Transaction<'_>,
    version: Ulid,
) -> laravel::Result<Vec<(Ulid, i64)>> {
    let named = db::query!(
        tx,
        "SELECT m.user_id, v.document_id FROM memberships m
         CROSS JOIN LATERAL approvals_for(m.user_id) a
         JOIN versions v ON v.company_id = m.company_id AND v.id = a.version_id
         WHERE m.deactivated_at IS NULL AND a.version_id = {version}"
    )
    .select_as::<(i64, Ulid)>()
    .await?;
    let Some((_, document)) = named.first().copied() else {
        return Ok(Vec::new());
    };
    let named: Vec<i64> = named.into_iter().map(|(id, _)| id).collect();
    let can = access::holding(tx, document, Some(&named), Level::Contribute).await?;
    Ok(can.into_iter().map(|person| (document, person)).collect())
}

/// Whoever asked for the approval of `version` last, if they still work here.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn whoever_asked(
    tx: &mut Transaction<'_>,
    version: Ulid,
) -> laravel::Result<Option<(Ulid, i64)>> {
    let rows = db::query!(
        tx,
        "SELECT v.document_id, a.asked_by FROM approvals a
         JOIN versions v ON v.company_id = a.company_id AND v.id = a.version_id
         JOIN memberships m ON m.company_id = a.company_id AND m.user_id = a.asked_by AND m.deactivated_at IS NULL
         WHERE a.version_id = {version}
         ORDER BY a.asked_at DESC, a.id DESC LIMIT 1"
    )
    .select_as::<(Ulid, i64)>()
    .await?;
    Ok(rows.into_iter().next())
}
