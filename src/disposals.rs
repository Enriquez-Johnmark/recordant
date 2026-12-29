//! Disposal with a second admin and a certificate (W11.3, D-237).
//!
//! - One admin prepares it, of Documents past their retention
//!   (`crate::retention`), and another approves it with the password. Only
//!   when nobody else manages all of its Folders may the first approve it
//!   too, and then the certificate says so.
//! - Approving looks at each Document again and takes out what may not go
//!   any more; the rest is deleted for good in one transaction, each through
//!   `trash::dispose`, so with its line in the ledger (D-199) and its entry
//!   in the Activity log.
//! - [`certificate`] says what was destroyed. A title is not kept here: it is
//!   read from the log's entry, where an erasure finds it (D-215).
//! - Who may know of one is the database's `disposals_seen_by` alone. Nobody
//!   else is told of any, so none has a number (D-056).

use std::collections::HashMap;
use std::fmt::Write as _;

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};

use crate::access::{self, Level};
use crate::activity::{self, Event};
use crate::mail::manila;
use crate::reentry::Reentered;
use crate::retention::{CountFrom, Rule};
use crate::trash::{self, DeletedVersion};
use crate::{details, leaving, tenancy};

/// The most Documents of one disposal, as the database says too.
pub const MOST: i64 = 100;

/// How many disposals that are done a page holds.
pub const PER_PAGE: i64 = 50;

pub const CHOOSE: &str = "Choose at least one Document.";
pub const TOO_MANY: &str = "A disposal has 100 Documents at most.";
pub const NOT_ANY_MORE: &str =
    "One of these can’t be disposed of any more. Look at the list again.";
pub const NOTHING_IS_OVER: &str = "Nothing you manage can be disposed of now.";
pub const DECIDED: &str = "This disposal was decided already.";
pub const NOTHING_LEFT: &str = "Nothing in it can be disposed of any more. Cancel it.";

/// What to prepare a disposal of.
#[laravel::input]
#[validate(authenticated)]
pub struct Chosen {
    #[serde(default)]
    pub documents: Vec<String>,
    /// Those that are over the longest, in place of chosen ones.
    #[serde(default)]
    pub longest: bool,
}

/// A Document that may be disposed of now, or that is in a disposal.
#[derive(Clone, Debug, db::FromRow)]
pub(crate) struct Due {
    pub id: Ulid,
    pub folder_id: Ulid,
    pub title: String,
    pub type_name: String,
    pub keep_years: i32,
    pub keep_from: CountFrom,
    pub keep_source: String,
    pub counted_from: Date,
    pub kept_until: Date,
}

impl Due {
    fn allowed(&self) -> Allowed {
        Allowed {
            type_name: self.type_name.clone(),
            rule: Rule {
                years: self.keep_years,
                from: self.keep_from,
                source: self.keep_source.clone(),
            },
            counted_from: self.counted_from,
            until: self.kept_until,
        }
    }
}

/// Prepare a disposal of what was chosen, and give its id.
///
/// # Errors
///
/// A validation error on `documents`, or the database's error. Callers have
/// checked `admin`.
pub async fn prepare(company: Ulid, admin: i64, chosen: &Chosen) -> laravel::Result<Ulid> {
    let mut wanted: Vec<Ulid> = Vec::new();
    if !chosen.longest {
        for id in &chosen.documents {
            let Ok(id) = id.trim().parse() else {
                invalid!(documents => NOT_ANY_MORE);
            };
            wanted.push(id);
        }
        wanted.sort_unstable();
        wanted.dedup();
        if wanted.is_empty() {
            invalid!(documents => CHOOSE);
        }
        if i64::try_from(wanted.len())? > MOST {
            invalid!(documents => TOO_MANY);
        }
    }
    let today = details::today()?;
    tenancy::within(company, async |tx| {
        let only = (!chosen.longest).then_some(wanted.as_slice());
        let due = access::may_be_disposed_of(tx, admin, today, only).await?;
        if chosen.longest && due.is_empty() {
            invalid!(documents => NOTHING_IS_OVER);
        }
        // The same words whether one is on hold, gone, or never theirs to see.
        if !chosen.longest && due.len() != wanted.len() {
            invalid!(documents => NOT_ANY_MORE);
        }
        let disposal = str::ulid();
        db::query!(
            tx,
            "INSERT INTO disposals (company_id, id, prepared_by) VALUES ({company}, {disposal}, {admin})"
        )
        .insert()
        .await?;
        for one in due {
            db::query!(
                tx,
                "INSERT INTO disposal_items (company_id, disposal_id, document_id, folder_id)
                 VALUES ({company}, {disposal}, {one.id}, {one.folder_id})"
            )
            .insert()
            .await?;
        }
        activity::record(tx, company, Some(admin), &Event::DisposalPrepared { disposal }).await?;
        Ok(disposal)
    })
    .await
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// It waits to be approved.
    Prepared,
    Done,
    Cancelled,
}

/// A disposal on the page that lists them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Summary {
    pub id: Ulid,
    pub state: State,
    /// None once they left the company.
    pub prepared_by: Option<String>,
    pub prepared_at: Timestamp,
    pub decided_by: Option<String>,
    pub decided_at: Option<Timestamp>,
    /// Nobody else could approve it.
    pub alone: bool,
    pub documents: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Page {
    pub prepared: Vec<Summary>,
    pub done: Vec<Summary>,
    pub page: i64,
    pub per_page: i64,
    pub total: i64,
}

/// The disposals the admin may know of: all that wait, and a page of those
/// that are done, the latest first. Callers have checked `admin`.
///
/// # Errors
///
/// Returns the database's error.
pub async fn page(company: Ulid, admin: i64, page: Option<i64>) -> laravel::Result<Page> {
    let mut page = page.unwrap_or(1).clamp(1, i64::MAX / PER_PAGE);
    tenancy::within(company, async |tx| {
        let (mut prepared, mut done) = (Vec::new(), Vec::new());
        for one in summaries(tx, admin, None).await? {
            match one.state {
                State::Prepared => prepared.push(one),
                State::Done => done.push(one),
                State::Cancelled => {}
            }
        }
        let total = i64::try_from(done.len())?;
        if (page - 1) * PER_PAGE >= total {
            page = 1;
        }
        let from = usize::try_from((page - 1) * PER_PAGE)?;
        let done = done
            .into_iter()
            .skip(from)
            .take(usize::try_from(PER_PAGE)?)
            .collect();
        Ok(Page {
            prepared,
            done,
            page,
            per_page: PER_PAGE,
            total,
        })
    })
    .await
}

/// Those the admin may know of, or `only` one of them.
async fn summaries(
    tx: &mut Transaction<'_>,
    admin: i64,
    only: Option<Ulid>,
) -> laravel::Result<Vec<Summary>> {
    db::query!(
        tx,
        "SELECT s.id, s.state, p.name AS prepared_by, s.prepared_at, d.name AS decided_by, s.decided_at, s.alone,
                (SELECT count(*) FROM disposal_items i
                 WHERE i.company_id = s.company_id AND i.disposal_id = s.id) AS documents
         FROM disposals s
         JOIN disposals_seen_by({admin}, {only}) seen ON seen.disposal_id = s.id
         LEFT JOIN users p ON p.id = s.prepared_by
         LEFT JOIN users d ON d.id = s.decided_by
         ORDER BY coalesce(s.decided_at, s.prepared_at) DESC, s.id DESC"
    )
    .select_as::<Summary>()
    .await
}

/// What allows a Document to go.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Allowed {
    pub type_name: String,
    pub rule: Rule,
    pub counted_from: Date,
    pub until: Date,
}

/// A Document of a disposal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Line {
    pub id: Ulid,
    /// None once an erasure took it from the Activity log, or when someone
    /// deleted it another way before the disposal was approved.
    pub title: Option<String>,
    /// Its Folder, while it can be disposed of.
    pub folder: Option<String>,
    /// None when it can’t be disposed of any more: it is taken out when the
    /// rest is approved.
    pub allowed: Option<Allowed>,
    /// What was deleted with it.
    pub versions: Vec<DeletedVersion>,
}

/// One disposal, for an admin who may know of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Shown {
    #[serde(flatten)]
    pub summary: Summary,
    pub lines: Vec<Line>,
    /// Whether whoever looks may approve it.
    pub may_approve: bool,
    /// The other admins who can, for whoever prepared it.
    pub approvers: Vec<String>,
}

/// # Errors
///
/// 404 when the admin may not know of it; or the database's error.
pub async fn show(company: Ulid, admin: i64, disposal: Ulid) -> laravel::Result<Shown> {
    let today = details::today()?;
    tenancy::within(company, async |tx| {
        let summary = one(tx, admin, disposal).await?;
        let lines = match summary.state {
            State::Done => deleted(tx, disposal).await?,
            _ => waiting(tx, admin, today, disposal).await?,
        };
        let prepared_by = prepared_by(tx, disposal).await?;
        let approvers = if summary.state == State::Prepared {
            access::who_can_approve(tx, disposal, prepared_by).await?
        } else {
            Vec::new()
        };
        Ok(Shown {
            may_approve: summary.state == State::Prepared
                && lines.iter().any(|line| line.allowed.is_some())
                && (admin != prepared_by || approvers.is_empty()),
            summary,
            lines,
            approvers,
        })
    })
    .await
}

async fn one(tx: &mut Transaction<'_>, admin: i64, disposal: Ulid) -> laravel::Result<Summary> {
    let Some(found) = summaries(tx, admin, Some(disposal)).await?.pop() else {
        laravel::abort!(404)
    };
    Ok(found)
}

async fn prepared_by(tx: &mut Transaction<'_>, disposal: Ulid) -> laravel::Result<i64> {
    let by: Option<i64> = db::query!(
        tx,
        "SELECT prepared_by FROM disposals WHERE id = {disposal}"
    )
    .scalar()
    .await?;
    by.ok_or_else(|| laravel::Error::msg("a disposal that is there says who prepared it"))
}

/// What is in one that waits, as far as it is still there.
async fn waiting(
    tx: &mut Transaction<'_>,
    admin: i64,
    today: Date,
    disposal: Ulid,
) -> laravel::Result<Vec<Line>> {
    let seen = access::folders(tx, admin, Level::Manage).await?;
    let ids = documents_of(tx, disposal).await?;
    let due = access::may_be_disposed_of(tx, admin, today, Some(&ids)).await?;
    let mut lines: Vec<Line> = due
        .into_iter()
        .map(|one| Line {
            id: one.id,
            folder: Some(access::path_of(&seen, one.folder_id)),
            allowed: Some(one.allowed()),
            title: Some(one.title),
            versions: Vec::new(),
        })
        .collect();
    let mut titles: HashMap<Ulid, String> =
        access::titles_of(tx, &ids).await?.into_iter().collect();
    for id in ids {
        if !lines.iter().any(|line| line.id == id) {
            lines.push(Line {
                id,
                title: titles.remove(&id),
                folder: None,
                allowed: None,
                versions: Vec::new(),
            });
        }
    }
    Ok(lines)
}

async fn documents_of(tx: &mut Transaction<'_>, disposal: Ulid) -> laravel::Result<Vec<Ulid>> {
    let ids = db::query!(
        tx,
        "SELECT document_id FROM disposal_items WHERE disposal_id = {disposal} ORDER BY document_id"
    )
    .select_as::<(Ulid,)>()
    .await?;
    Ok(ids.into_iter().map(|(id,)| id).collect())
}

#[derive(db::FromRow)]
struct Kept {
    document_id: Ulid,
    type_name: String,
    keep_years: i32,
    keep_from: CountFrom,
    keep_source: String,
    counted_from: Date,
    kept_until: Date,
    versions: String,
}

/// What was deleted in one that is done.
async fn deleted(tx: &mut Transaction<'_>, disposal: Ulid) -> laravel::Result<Vec<Line>> {
    let kept = db::query!(
        tx,
        "SELECT document_id, type_name, keep_years, keep_from, keep_source, counted_from, kept_until,
                versions::text AS versions
         FROM disposal_items WHERE disposal_id = {disposal}
         ORDER BY kept_until, document_id"
    )
    .select_as::<Kept>()
    .await?;
    let ids: Vec<Ulid> = kept.iter().map(|one| one.document_id).collect();
    let mut titles = activity::titles_of_deleted(tx, &ids).await?;
    kept.into_iter()
        .map(|one| {
            Ok(Line {
                id: one.document_id,
                title: titles.remove(&one.document_id),
                folder: None,
                allowed: Some(Allowed {
                    type_name: one.type_name,
                    rule: Rule {
                        years: one.keep_years,
                        from: one.keep_from,
                        source: one.keep_source,
                    },
                    counted_from: one.counted_from,
                    until: one.kept_until,
                }),
                versions: serde_json::from_str(&one.versions)?,
            })
        })
        .collect()
}

/// Lock one that the admin may know of and that waits, so that it is decided
/// once.
async fn undecided(
    tx: &mut Transaction<'_>,
    admin: i64,
    disposal: Ulid,
) -> laravel::Result<Summary> {
    db::query!(
        tx,
        "SELECT id FROM disposals WHERE id = {disposal} FOR UPDATE"
    )
    .select()
    .await?;
    let found = one(tx, admin, disposal).await?;
    if found.state != State::Prepared {
        invalid!(disposal => DECIDED);
    }
    Ok(found)
}

/// Take `document` out of a disposal that waits. It stays as it is.
///
/// # Errors
///
/// 404 when the admin may not know of the disposal or it has no such
/// Document, a validation error when it was decided already; or the
/// database's error.
pub async fn take_out(
    company: Ulid,
    admin: i64,
    disposal: Ulid,
    document: Ulid,
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        undecided(tx, admin, disposal).await?;
        if drop_item(tx, disposal, document).await? == 0 {
            laravel::abort!(404);
        }
        Ok(())
    })
    .await
}

async fn drop_item(
    tx: &mut Transaction<'_>,
    disposal: Ulid,
    document: Ulid,
) -> laravel::Result<u64> {
    db::query!(
        tx,
        "DELETE FROM disposal_items WHERE disposal_id = {disposal} AND document_id = {document}"
    )
    .delete()
    .await
}

/// Cancel a disposal that waits. Its Documents stay as they are.
///
/// # Errors
///
/// As [`take_out`].
pub async fn cancel(company: Ulid, admin: i64, disposal: Ulid) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        undecided(tx, admin, disposal).await?;
        db::query!(
            tx,
            "UPDATE disposals SET state = 'cancelled', decided_by = {admin} WHERE id = {disposal}"
        )
        .update()
        .await?;
        activity::record(
            tx,
            company,
            Some(admin),
            &Event::DisposalCancelled { disposal },
        )
        .await
    })
    .await
}

/// What an approval did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Approved {
    pub deleted: usize,
    /// How many could not go any more, and stay.
    pub left: usize,
}

/// Approve a disposal, which deletes what is in it for good: all or nothing.
///
/// # Errors
///
/// 404 when the admin may not know of it; a validation error on `disposal`
/// when it was decided already, nothing in it may go, or another admin has
/// to approve it; or the database's error.
pub async fn approve(
    _reentered: &Reentered,
    company: Ulid,
    admin: i64,
    disposal: Ulid,
) -> laravel::Result<Approved> {
    let today = details::today()?;
    let (gone, left) = tenancy::within(company, async |tx| {
        undecided(tx, admin, disposal).await?;
        let prepared_by = prepared_by(tx, disposal).await?;
        let alone = admin == prepared_by;
        if alone {
            let others = access::who_can_approve(tx, disposal, prepared_by).await?;
            if !others.is_empty() {
                let who = others.join(", ");
                invalid!(disposal => format!("You prepared it, so another admin has to approve it: {who}."));
            }
        }
        let ids = documents_of(tx, disposal).await?;
        // Whoever changes one, moves it or puts it on hold waits, or was
        // first and is seen now.
        access::lock_documents(tx, &ids).await?;
        let due = access::may_be_disposed_of(tx, admin, today, Some(&ids)).await?;
        if due.is_empty() {
            invalid!(disposal => NOTHING_LEFT);
        }
        for id in ids.iter().filter(|id| !due.iter().any(|one| one.id == **id)) {
            drop_item(tx, disposal, *id).await?;
        }
        let left = ids.len() - due.len();
        let project = crate::projects::word(tx).await?.one;
        let mut gone = Vec::new();
        for one in due {
            let allowed = one.allowed();
            let reason = reason(&allowed.rule, &project);
            let (keys, versions) =
                trash::dispose(tx, company, admin, (one.id, one.folder_id), &reason).await?;
            let versions = serde_json::to_string(&versions)?;
            let rule = allowed.rule;
            let from = rule.from.name();
            db::query!(
                tx,
                "UPDATE disposal_items
                 SET folder_id = {one.folder_id}, type_name = {allowed.type_name}, keep_years = {rule.years},
                     keep_from = {from}, keep_source = {rule.source}, counted_from = {allowed.counted_from},
                     kept_until = {allowed.until}, versions = {versions}::jsonb
                 WHERE disposal_id = {disposal} AND document_id = {one.id}"
            )
            .update()
            .await?;
            gone.push((one.id, keys));
        }
        db::query!(
            tx,
            "UPDATE disposals SET state = 'done', decided_by = {admin}, alone = {alone} WHERE id = {disposal}"
        )
        .update()
        .await?;
        let done = Event::DisposalDone { disposal, documents: gone.len(), alone };
        activity::record(tx, company, Some(admin), &done).await?;
        Ok((gone, left))
    })
    .await?;
    let deleted = gone.len();
    trash::remove_disposed(company, gone).await;
    Ok(Approved { deleted, left })
}

fn reason(rule: &Rule, project: &str) -> String {
    format!(
        "It was kept for {} from {}, as its type says: {}",
        years(rule.years),
        rule.from.said(project),
        rule.source
    )
}

/// A file that says what a disposal destroyed, and what is left until when.
///
/// # Errors
///
/// 404 when the admin may not know of it or it is not done; or the
/// database's error.
pub async fn certificate(company: Ulid, admin: i64, disposal: Ulid) -> laravel::Result<String> {
    let shown = show(company, admin, disposal).await?;
    let (State::Done, Some(at)) = (shown.summary.state, shown.summary.decided_at) else {
        laravel::abort!(404)
    };
    let ((name, legal_name), project) = tenancy::within(company, async |tx| {
        // The guard shows a company its own row alone.
        let names = db::query!(
            tx,
            "SELECT name, coalesce(legal_name, name) AS legal_name FROM companies WHERE id = app_company_id()"
        )
        .select_one_as::<(String, String)>()
        .await?
        .ok_or_else(|| laravel::Error::msg("no company"))?;
        Ok((names, crate::projects::word(tx).await?.one))
    })
    .await?;
    let who = |name: &Option<String>| {
        name.clone()
            .unwrap_or_else(|| "someone who left".to_owned())
    };
    let day = |moment: Timestamp| manila(moment.as_second());
    let documents = match shown.lines.len() {
        1 => "1 Document".to_owned(),
        many => format!("{many} Documents"),
    };
    Ok(format!(
        include_str!("disposals/certificate.txt"),
        name = name,
        legal_name = legal_name,
        id = disposal,
        prepared = day(shown.summary.prepared_at),
        prepared_by = who(&shown.summary.prepared_by),
        approved = day(at),
        approved_by = who(&shown.summary.decided_by),
        second = if shown.summary.alone {
            "The same person prepared and approved it: no other admin managed all of its\nFolders at that time."
        } else {
            "One admin prepared it and another approved it."
        },
        documents = documents,
        lines = written(&shown.lines, &project)?,
        backups = day(leaving::after(at, leaving::BACKUP_DAYS)?),
        backup_days = leaving::BACKUP_DAYS,
    ))
}

fn written(lines: &[Line], project: &str) -> laravel::Result<String> {
    let mut text = String::new();
    for (at, line) in lines.iter().enumerate() {
        let title = line.title.as_deref().unwrap_or("(its title was erased)");
        writeln!(text, "{}. {title}", at + 1)?;
        writeln!(text, "   Number:      {}", line.id)?;
        if let Some(allowed) = &line.allowed {
            let day = |day: Date| day.strftime("%B %-d, %Y");
            writeln!(text, "   Type:        {}", allowed.type_name)?;
            writeln!(
                text,
                "   Kept until:  {} ({} from {}, {})",
                day(allowed.until),
                years(allowed.rule.years),
                allowed.rule.from.said(project),
                day(allowed.counted_from)
            )?;
            writeln!(text, "   Required by: {}", allowed.rule.source)?;
        }
        for version in &line.versions {
            writeln!(
                text,
                "   Version {}:   SHA-256 {}, {} bytes",
                version.number, version.sha256, version.size
            )?;
        }
        text.push('\n');
    }
    Ok(text)
}

fn years(many: i32) -> String {
    format!("{many} {}", if many == 1 { "year" } else { "years" })
}
