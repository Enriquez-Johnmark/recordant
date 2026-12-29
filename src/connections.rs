//! Connections (W15.1, D-240): other software at work in a company through
//! the API, with a key of its own.
//!
//! - **A connection acts as whoever made it.** It reaches what they can reach
//!   at that moment and no more: every request asks the company's guard, their
//!   role and the Folders as a page does. Of what they may do it keeps only
//!   what its [`Scope`]s say, and never what an admin alone may do.
//! - **Making one takes the ability to connect** ([`Ability::Connect`]) and
//!   the password again. It works only while its maker has that ability, works
//!   in the company and the company is active.
//! - **The key is shown once.** The database keeps its hash. It lasts a year
//!   at most, and its maker or an admin can end it at any time.
//! - **[`require`] is the API's only way to a company,** as
//!   `abilities::require` is a page's (Semgrep checks it).
//! - What is done through one says so in the Activity log: [`through`] names
//!   it for the request, and for the jobs the request starts.

use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::context;
use laravel::db::{self, Transaction};
use laravel::prelude::*;
use laravel::str::{self, Ulid};
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::abilities::{self, Abilities, Ability};
use crate::activity::{self, Event};
use crate::models::User;
use crate::reentry::Reentered;
use crate::security::{self, Reason};
use crate::{forms, leaving, mfa, tenancy, webhooks};

/// How many a company may have that work.
pub const MOST: i64 = 50;
/// How many days one can last, as the form offers them.
pub const DAYS: [i64; 3] = [90, 180, 365];
/// What a key starts with, so that whoever finds one knows what it is.
pub const PREFIX: &str = "rcd_";

const NAME_NEEDED: &str = "Name the software that will use the key.";
const SCOPE_NEEDED: &str = "Choose at least one thing it can do.";
const DAYS_UNKNOWN: &str = "Choose how long the key works.";
pub const TOO_MANY: &str =
    "A company can have at most 50 connections. End one that is no longer used.";
/// What a request without a key that works is told, whatever is wrong.
pub const NO_KEY: &str = "Send a key that works, as \"Authorization: Bearer <key>\".";

/// What a connection may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Read Folders, Documents, Contacts and Projects, never a file.
    Read,
    /// Download files, if its maker may.
    Download,
    /// Add and change Contacts and Projects, and link Documents to them.
    Write,
    /// Send files: to the Inbox, or filed for a Contact or a Project.
    Send,
}

impl Scope {
    pub const ALL: [Self; 4] = [Self::Read, Self::Download, Self::Write, Self::Send];

    /// The name the database and the API have for it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Download => "download",
            Self::Write => "write",
            Self::Send => "send",
        }
    }

    /// The ability its maker needs for it.
    const fn needs(self) -> Ability {
        match self {
            Self::Download => Ability::Download,
            Self::Read | Self::Write | Self::Send => Ability::Use,
        }
    }

    const fn changes(self) -> bool {
        matches!(self, Self::Write | Self::Send)
    }
}

/// The connection a request came through, as its context keeps it.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Through {
    company: Ulid,
    id: Ulid,
}

/// The context's name for it; hidden, so that no log line carries it.
const THROUGH: &str = "connection";
/// Its name, for the Activity log, once the company was asked.
const NAME: &str = "connection_name";

/// The name of the connection this request, or the one that started this job,
/// came through.
#[must_use]
pub fn through() -> Option<String> {
    context::get_hidden(NAME)
}

/// The id of the connection of this request, once its key was read.
#[must_use]
pub fn id() -> Option<Ulid> {
    context::get_hidden::<Through>(THROUGH).map(|through| through.id)
}

/// A key's stored form: its SHA-256. A key is 40 random letters and digits, so
/// no slow hash is needed.
fn hash(key: &str) -> String {
    hex::encode(Sha256::digest(key.as_bytes()))
}

/// Who a request with a key is, for the routes of the API.
#[singleton]
pub struct Keys;

#[derive(db::FromRow)]
struct Of {
    company_id: Ulid,
    id: Ulid,
    user_id: i64,
}

impl RequestGuard for Keys {
    type User = User;

    async fn user(&self, request: &Request) -> laravel::Result<Option<User>> {
        let Some(key) = request.bearer_token().filter(|key| key.starts_with(PREFIX)) else {
            return Ok(None);
        };
        let hash = hash(key);
        let found = db::query!("SELECT company_id, id, user_id FROM connection_of_key({hash})")
            .select_one_as::<Of>()
            .await?;
        let Some(found) = found else {
            return Ok(None);
        };
        context::add_hidden(
            THROUGH,
            Through {
                company: found.company_id,
                id: found.id,
            },
        );
        User::behind_a_key(found.user_id).await
    }
}

/// The company a request of the API works in, and what may be done there.
#[derive(Clone, Copy, Debug)]
pub struct Connected {
    pub company: Ulid,
    pub user: i64,
    /// Its maker's, as far as the connection has them.
    pub abilities: Abilities,
}

/// A connection as its own answer has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Itself {
    pub company: String,
    pub connection: String,
    pub scopes: Vec<String>,
    pub expires_at: String,
}

#[derive(db::FromRow)]
struct Row {
    user_id: i64,
    name: String,
    company: String,
    scopes: String,
    expires_at: String,
    /// It was used in this minute already.
    fresh: bool,
}

/// The connection of this request, if it has `scope`; the company it is for,
/// and what its maker may do there now.
///
/// # Errors
///
/// 401 without a connection; 403 when it lacks `scope`, its maker the ability
/// to connect or to do this, or the company is leaving and this changes
/// something; or the database's error.
pub async fn require(scope: Scope) -> laravel::Result<Connected> {
    Ok(asked(Some(scope)).await?.0)
}

/// The connection of this request, whatever it may do.
///
/// # Errors
///
/// As [`require`].
pub async fn itself() -> laravel::Result<Itself> {
    Ok(asked(None).await?.1)
}

async fn asked(scope: Option<Scope>) -> laravel::Result<(Connected, Itself)> {
    let Some(Through { company, id }) = context::get_hidden::<Through>(THROUGH) else {
        laravel::abort!(401, NO_KEY)
    };
    let (row, abilities, leaves) = tenancy::within(company, async |tx| {
        let row = db::query!(
            tx,
            "SELECT k.user_id, k.name, c.name AS company, array_to_string(k.scopes, ',') AS scopes,
                    to_char(k.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS expires_at,
                    coalesce(k.last_used_at > now() - interval '1 minute', false) AS fresh
             FROM connections k JOIN companies c ON c.id = k.company_id
             WHERE k.id = {id} AND k.ended_at IS NULL"
        )
        .select_one_as::<Row>()
        .await?;
        let Some(row) = row else {
            laravel::abort!(401, NO_KEY)
        };
        let abilities = abilities::in_company(tx, row.user_id).await?;
        let leaves = leaving::since(tx, company).await?.is_some();
        Ok((row, abilities, leaves))
    })
    .await?;
    let user = row.user_id;
    context::add_hidden(NAME, row.name.clone());
    abilities.require(Ability::Connect, user, company).await?;
    let scopes: Vec<String> = row.scopes.split(',').map(str::to_owned).collect();
    let has = |scope: Scope| scopes.iter().any(|one| one == scope.name());
    if let Some(scope) = scope {
        if !has(scope) {
            security::record_or_report(security::Event::AccessRefused {
                user,
                company: Some(company),
                reason: Reason::NotInScope,
            })
            .await;
            laravel::abort!(
                403,
                format!(
                    "This connection does not have the scope \"{}\".",
                    scope.name()
                )
            );
        }
        abilities.require(scope.needs(), user, company).await?;
        if scope.changes() && leaves {
            laravel::abort!(403, leaving::read_only());
        }
    }
    if !row.fresh {
        tenancy::within(company, async |tx| {
            db::query!(
                tx,
                "UPDATE connections SET last_used_at = now() WHERE id = {id} AND ended_at IS NULL"
            )
            .update()
            .await
        })
        .await?;
    }
    let mut kept = Abilities::NONE.with(Ability::Use);
    if has(Scope::Download) && abilities.has(Ability::Download) {
        kept = kept.with(Ability::Download);
    }
    Ok((
        Connected {
            company,
            user,
            abilities: kept,
        },
        Itself {
            company: row.company,
            connection: row.name,
            scopes,
            expires_at: row.expires_at,
        },
    ))
}

/// A new connection as typed.
#[laravel::input]
#[validate(authenticated)]
pub struct Typed {
    #[serde(default)]
    #[validate(max_length(300))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_items(10))]
    scopes: Vec<Scope>,
    #[serde(default)]
    days: Option<i64>,
}

/// Make a connection for `user`, and give its key: this is the one time it is
/// there to be read.
///
/// # Errors
///
/// 403 without the ability to connect; a form error for what does not fit,
/// for a scope whose ability they lack, or past [`MOST`]; or the database's
/// error.
pub async fn make(
    _reentered: &Reentered,
    company: Ulid,
    user: i64,
    typed: &Typed,
) -> laravel::Result<String> {
    let mut errors = laravel::validation::InvalidInput::new();
    let name = forms::line(
        "name",
        typed.name.as_deref(),
        60,
        &mut |field: &str, message: &str| {
            errors.add(field, message);
        },
    );
    if name.is_none() && errors.is_empty() {
        errors.add("name", NAME_NEEDED);
    }
    let days = typed.days.filter(|days| DAYS.contains(days));
    if days.is_none() {
        errors.add("days", DAYS_UNKNOWN);
    }
    let scopes: Vec<Scope> = Scope::ALL
        .into_iter()
        .filter(|scope| typed.scopes.contains(scope))
        .collect();
    if scopes.is_empty() {
        errors.add("scopes", SCOPE_NEEDED);
    }
    let (Some(name), Some(days), true) = (name, days, errors.is_empty()) else {
        return Err(errors.into());
    };
    let key = format!("{PREFIX}{}", str::random(40));
    let (hash, end) = (hash(&key), &key[key.len() - 4..]);
    let listed = scopes
        .iter()
        .map(|scope| scope.name())
        .collect::<Vec<_>>()
        .join(",");
    let id = str::ulid();
    let from = i64::try_from(mfa::now())?;
    let until = from + days * 24 * 60 * 60;
    abilities::within_requiring(company, user, Ability::Connect, async |tx| {
        take_turns(tx, company).await?;
        let has = abilities::in_company(tx, user).await?;
        if !scopes.iter().all(|scope| has.has(scope.needs())) {
            invalid!(scopes => "Your role does not allow downloads, so a connection of yours cannot download either.");
        }
        let there: Option<i64> = db::query!(
            tx,
            "SELECT count(*) FROM connections WHERE ended_at IS NULL AND expires_at > now()"
        )
        .scalar()
        .await?;
        if there.unwrap_or_default() >= MOST {
            invalid!(name => TOO_MANY);
        }
        db::query!(
            tx,
            "INSERT INTO connections (company_id, id, user_id, name, scopes, key_hash, key_end, created_at, expires_at)
             VALUES ({company}, {id}, {user}, {name}, string_to_array({listed}, ','), {hash}, {end},
                     to_timestamp({from}), to_timestamp({until}))"
        )
        .insert()
        .await?;
        let event = Event::ConnectionMade {
            connection: id,
            name: &name,
            scopes: &scopes,
            days,
        };
        activity::record(tx, company, Some(user), &event).await
    })
    .await?;
    Ok(key)
}

/// One at a time in a company, so that [`MOST`] holds.
async fn take_turns(tx: &mut Transaction<'_>, company: Ulid) -> laravel::Result<()> {
    db::query!(
        tx,
        "SELECT pg_advisory_xact_lock(hashtextextended('recordant.connections:' || {company}::text, 0))"
    )
    .select()
    .await?;
    Ok(())
}

/// A connection in the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Listed {
    pub id: Ulid,
    pub name: String,
    /// Who made it, in whose name it works.
    pub by: Option<String>,
    pub own: bool,
    /// With commas between.
    pub scopes: String,
    pub key_end: String,
    pub made_at: String,
    pub expires_at: String,
    pub last_used_at: Option<String>,
    /// `works`, `expired`, `ended`, or `idle` while its maker may not connect
    /// software or no longer works here.
    pub state: String,
    pub ended_at: Option<String>,
    pub ended_by: Option<String>,
    /// Where it is told of what happens (W15.2), and of what, with commas.
    pub told_at: Option<String>,
    pub told_of: Option<String>,
    /// What came back the last time: a status of HTTP, or 0 for no answer.
    pub answered: Option<i32>,
    pub answered_at: Option<String>,
    pub failing_since: Option<String>,
    pub told_no_more_at: Option<String>,
}

/// The connections `user` may see, those that work first: their own, and every
/// one for an admin.
///
/// # Errors
///
/// Returns the database's error.
pub async fn all(company: Ulid, user: i64, admin: bool) -> laravel::Result<Vec<Listed>> {
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "SELECT k.id, k.name, u.name AS by, k.user_id = {user} AS own,
                    array_to_string(k.scopes, ',') AS scopes, k.key_end,
                    to_char(k.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS made_at,
                    to_char(k.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS expires_at,
                    to_char(k.last_used_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS last_used_at,
                    CASE WHEN k.ended_at IS NOT NULL THEN 'ended'
                         WHEN k.expires_at <= now() THEN 'expired'
                         WHEN m.deactivated_at IS NOT NULL OR NOT 'connect' = ANY (r.abilities) THEN 'idle'
                         ELSE 'works' END AS state,
                    to_char(k.ended_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ended_at,
                    e.name AS ended_by,
                    w.url AS told_at, array_to_string(w.events, ',') AS told_of, w.answered,
                    to_char(w.answered_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS answered_at,
                    to_char(w.failing_since AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS failing_since,
                    to_char(w.stopped_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS told_no_more_at
             FROM connections k
             LEFT JOIN webhooks w ON w.company_id = k.company_id AND w.connection_id = k.id
             JOIN memberships m ON m.company_id = k.company_id AND m.user_id = k.user_id
             JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
             LEFT JOIN users u ON u.id = k.user_id
             LEFT JOIN users e ON e.id = k.ended_by
             WHERE k.user_id = {user} OR {admin}
             ORDER BY k.ended_at IS NOT NULL OR k.expires_at <= now(), k.id DESC
             LIMIT 200"
        )
        .select_as::<Listed>()
        .await
    })
    .await
}

/// End connection `id` for good: `user`'s own, or any for an `admin`. One that
/// ended already is left as it is.
///
/// # Errors
///
/// 404 for one that is neither, or the database's error.
pub async fn end(company: Ulid, user: i64, admin: bool, id: Ulid) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        let found: Option<bool> = db::query!(
            tx,
            "SELECT ended_at IS NOT NULL FROM connections
             WHERE id = {id} AND (user_id = {user} OR {admin}) FOR UPDATE"
        )
        .scalar()
        .await?;
        match found {
            None => laravel::abort!(404),
            Some(true) => Ok(()),
            Some(false) => end_one(tx, company, user, id).await,
        }
    })
    .await
}

/// End every connection of `member`, who was deactivated by `actor`: one that
/// comes back makes new ones.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn end_all_of(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    member: i64,
) -> laravel::Result<()> {
    let ids = db::query!(
        tx,
        "SELECT id FROM connections WHERE user_id = {member} AND ended_at IS NULL AND expires_at > now()
         ORDER BY id FOR UPDATE"
    )
    .select_as::<(Ulid,)>()
    .await?;
    for (id,) in ids {
        end_one(tx, company, actor, id).await?;
    }
    Ok(())
}

async fn end_one(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    id: Ulid,
) -> laravel::Result<()> {
    let name: Option<String> = db::query!(
        tx,
        "UPDATE connections SET ended_at = now(), ended_by = {actor} WHERE id = {id} RETURNING name"
    )
    .scalar()
    .await?;
    webhooks::forget(tx, id).await?;
    let event = Event::ConnectionEnded {
        connection: id,
        name: &name.unwrap_or_default(),
    };
    activity::record(tx, company, Some(actor), &event).await
}
