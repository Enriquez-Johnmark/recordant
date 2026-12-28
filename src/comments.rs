//! Comments on a Document, with mentions (W10.6, D-230).
//!
//! - Whoever has Contribute on the Folder reads and writes them. Someone with
//!   View is told nothing of them, not even that there are none to see: one
//!   may speak of a Draft (D-053, D-158). So nothing here is read before
//!   [`Gate::document`] with Contribute.
//! - A mention gives nobody access. Someone it names who cannot read the
//!   comment is sent nothing, now or later, and [`add`] says who that was.
//! - What was written never changes. Deleting one takes its words away for
//!   good, also after a restore from backup ([`delete_again`], D-199), and
//!   leaves that there was one.
//! - The Activity log says that someone commented, never what.

use std::collections::BTreeSet;

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::validation::invalid;
use serde::Serialize;

use crate::access::{self, Level};
use crate::activity::{self, Event};
use crate::activity_words::Who;
use crate::holds::{self, Erased};
use crate::ledger::{self, Item};
use crate::trash::Category;
use crate::{exports, personal_data};

/// The longest a comment can be, in characters; the database holds it too.
const LONGEST: usize = 2000;
/// How many the page shows first, the newest, and how many more each time.
pub const SHOWN: i64 = 50;
/// The most one page shows.
pub const MOST: i64 = 1000;

/// What someone wants to say.
#[laravel::input]
#[validate(authenticated)]
pub struct Said {
    #[serde(default)]
    #[validate(max_length(20000))]
    comment: String,
    /// The ids of the people it mentions.
    #[serde(default)]
    #[validate(max_items(50))]
    mentions: Vec<i64>,
}

/// Someone to choose from a list of people.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Person {
    pub id: i64,
    pub name: String,
    /// Only where another has the same name.
    pub email: Option<String>,
}

/// One comment, as a Document's page shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Comment {
    pub id: Ulid,
    pub by: Who,
    /// When it was written, in UTC.
    pub at: String,
    /// What it says; none once it was deleted.
    pub says: Option<String>,
    /// The names it mentions, each after an @ in what it says.
    pub mentions: Vec<String>,
    pub can_delete: bool,
}

/// The comments of a Document, for someone who may read them.
#[derive(Debug, Serialize)]
pub struct OnDocument {
    /// The newest, the oldest of them first.
    comments: Vec<Comment>,
    /// How many to ask for to see earlier ones; none when these are all.
    more: Option<i64>,
    people: Vec<Person>,
}

#[derive(db::FromRow)]
struct Row {
    id: Ulid,
    author_id: i64,
    author: Option<String>,
    at: String,
    says: Option<String>,
    #[db(json)]
    mentions: Vec<String>,
}

/// The newest `limit` comments of `document` for `user`, who holds `level` on
/// its Folder; none for someone who may not know of them.
///
/// # Errors
///
/// Returns the database's error.
pub async fn of(
    tx: &mut Transaction<'_>,
    user: i64,
    document: Ulid,
    level: Level,
    limit: i64,
) -> laravel::Result<Option<OnDocument>> {
    if level < Level::Contribute {
        return Ok(None);
    }
    let limit = limit.clamp(SHOWN, MOST);
    // One more than is shown says whether there are more.
    let one_more = limit + 1;
    let mut rows = db::query!(
        tx,
        "SELECT c.id, c.author_id, u.name AS author, c.body AS says,
                to_char(c.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at,
                (SELECT coalesce(jsonb_agg(p.name ORDER BY p.name), '[]')
                 FROM comment_mentions m JOIN users p ON p.id = m.user_id
                 WHERE m.company_id = c.company_id AND m.comment_id = c.id) AS mentions
         FROM comments c
         LEFT JOIN users u ON u.id = c.author_id
         WHERE c.document_id = {document}
         ORDER BY c.created_at DESC, c.id DESC
         LIMIT {one_more}"
    )
    .select_as::<Row>()
    .await?;
    let shown = usize::try_from(limit)?;
    let more = rows.len() > shown;
    rows.truncate(shown);
    let comments = rows
        .into_iter()
        .rev()
        .map(|row| Comment {
            id: row.id,
            can_delete: row.says.is_some() && may_delete(user, level, row.author_id),
            by: Who::new(Some(row.author_id), row.author),
            at: row.at,
            says: row.says,
            mentions: row.mentions,
        })
        .collect();
    Ok(Some(OnDocument {
        comments,
        more: (more && limit < MOST).then_some(limit + SHOWN),
        people: people(tx).await?,
    }))
}

fn may_delete(user: i64, level: Level, author: i64) -> bool {
    author == user || level >= Level::Manage
}

/// Everyone who works in the company, by name.
async fn people(tx: &mut Transaction<'_>) -> laravel::Result<Vec<Person>> {
    let rows = db::query!(
        tx,
        "SELECT u.id, u.name,
                CASE WHEN count(*) OVER (PARTITION BY lower(u.name)) > 1 THEN u.email END AS email
         FROM memberships m JOIN users u ON u.id = m.user_id
         WHERE m.deactivated_at IS NULL
         ORDER BY lower(u.name), u.id"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            Ok(Person {
                id: row.try_get("id")?,
                name: row.try_get("name")?,
                email: row.try_get("email")?,
            })
        })
        .collect()
}

/// Add what `actor` says to `document`, and give back the names of those it
/// mentions who cannot read it, and so are not told.
///
/// # Errors
///
/// Returns 404 or 403 for someone who may not comment on it, a validation
/// error on `comment`, or the database's error.
pub async fn add(
    company: Ulid,
    actor: i64,
    document: Ulid,
    said: &Said,
) -> laravel::Result<Vec<String>> {
    let says = said.comment.replace("\r\n", "\n");
    let says = says.trim();
    if says.is_empty() {
        invalid!(comment => "Write a comment first.");
    }
    if says.chars().count() > LONGEST {
        invalid!(comment => "A comment can have at most 2,000 characters.");
    }
    access::within(company, actor, async |tx, gate| {
        gate.document(tx, document, Level::Contribute).await?;
        let people = people(tx).await?;
        let mut mentioned = Vec::new();
        for id in said.mentions.iter().copied().collect::<BTreeSet<_>>() {
            let Some(person) = people.iter().find(|person| person.id == id) else {
                invalid!(comment => "Mention people from the list.");
            };
            // Taken out of the text again, it mentions them no more.
            if says.contains(&format!("@{}", person.name)) {
                mentioned.push(person);
            }
        }
        let id = str::ulid();
        db::query!(
            tx,
            "INSERT INTO comments (company_id, id, document_id, author_id, body)
             VALUES ({company}, {id}, {document}, {actor}, {says})"
        )
        .insert()
        .await?;
        for person in &mentioned {
            db::query!(
                tx,
                "INSERT INTO comment_mentions (company_id, comment_id, user_id)
                 VALUES ({company}, {id}, {person.id})"
            )
            .insert()
            .await?;
        }
        let event = Event::Commented {
            document,
            comment: id,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        let ids: Vec<i64> = mentioned.iter().map(|person| person.id).collect();
        let can = access::holding(tx, document, Some(&ids), Level::Contribute).await?;
        Ok(mentioned
            .into_iter()
            .filter(|person| !can.contains(&person.id))
            .map(|person| person.name.clone())
            .collect())
    })
    .await
}

/// Delete the comment `id` of `document` for good: one's own, or any for
/// someone who manages the Folder.
///
/// # Errors
///
/// Returns 404 or 403 for someone who may not, or the database's error.
pub async fn delete(company: Ulid, actor: i64, document: Ulid, id: Ulid) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        gate.document(tx, document, Level::Contribute).await?;
        let author: Option<i64> = db::query!(
            tx,
            "SELECT author_id FROM comments
             WHERE id = {id} AND document_id = {document} AND deleted_at IS NULL"
        )
        .scalar()
        .await?;
        let Some(author) = author else {
            laravel::abort!(404)
        };
        if author != actor {
            gate.document(tx, document, Level::Manage).await?;
        }
        if holds::keeps(tx, Erased::Comment, id).await? {
            invalid!(comment => holds::ASK_AN_ADMIN);
        }
        if !gone(tx, company, id, Some(actor)).await? {
            // Someone else was first, and has the entry.
            laravel::abort!(404)
        }
        let event = Event::CommentDeleted {
            document,
            comment: id,
            own: author == actor,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await?;
    personal_data::clear_exports(company).await;
    Ok(())
}

async fn gone(
    tx: &mut Transaction<'_>,
    company: Ulid,
    id: Ulid,
    by: Option<i64>,
) -> laravel::Result<bool> {
    ledger::note(tx, company, Item::Comment(id), Category::Erasure).await?;
    exports::withdraw(tx).await?;
    let gone: Option<bool> = db::query!(tx, "SELECT delete_comment({id}, {by}::bigint)")
        .scalar()
        .await?;
    Ok(gone == Some(true))
}

/// Delete `id` again after a restore from backup brought it back (W7.4), and
/// say whether it had.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn delete_again(
    tx: &mut Transaction<'_>,
    company: Ulid,
    id: Ulid,
) -> laravel::Result<bool> {
    let document: Option<Ulid> = db::query!(
        tx,
        "SELECT document_id FROM comments WHERE id = {id} AND deleted_at IS NULL"
    )
    .scalar()
    .await?;
    let Some(document) = document else {
        return Ok(false);
    };
    gone(tx, company, id, None).await?;
    let event = Event::CommentDeleted {
        document,
        comment: id,
        own: false,
    };
    activity::record(tx, company, None, &event).await?;
    Ok(true)
}

/// A comment a person's name is in, or that they wrote (W11.4, D-215).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Naming {
    pub id: Ulid,
    pub document: Ulid,
    pub title: String,
    pub by: String,
    pub says: String,
    /// When it was written, in UTC.
    pub at: String,
}

/// The comments `user` can read that hold a name by `naming`
/// (`search::naming`) or were written by someone who has it: up to `most`,
/// the newest first, and whether there are more.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn naming(
    tx: &mut Transaction<'_>,
    user: i64,
    naming: &str,
    most: usize,
) -> laravel::Result<(Vec<Naming>, bool)> {
    let mut rows = access::comments_naming(tx, user, naming, most + 1).await?;
    let more = rows.len() > most;
    rows.truncate(most);
    Ok((rows, more))
}
