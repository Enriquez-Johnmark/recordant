//! Webhooks (W15.2, D-241): what a connection's software is told of, at an
//! address of its own, so that it need not keep asking.
//!
//! - **It is told an id and what happened,** never a name, a title or a word.
//!   What it wants to know it asks through the API, with its key.
//! - **In its maker's name.** Whether they may know of it is asked when it is
//!   sent ([`access::to_tell_software`]). What they may not is dropped, and
//!   nothing says that it was.
//! - **Written with the change.** [`wait`] is called by the Activity log's
//!   writer for every entry, in the change's own transaction, so an event is
//!   told if and only if it happened. [`send_due`], every minute, sends it.
//! - **Signed,** as Standard Webhooks says, with a secret only the two have.
//! - **To a public address alone.** An address inside our own network, or a
//!   name that leads there, is refused when it is given and again whenever it
//!   is used ([`is_public`]), and no answer sends us on to another.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures_util::StreamExt;
use futures_util::stream;
use hmac::{Hmac, Mac};
use laravel::config::Section;
use laravel::crypt;
use laravel::db::{self, Transaction};
use laravel::http::client::Client;
use laravel::http::client::reqwest::dns::{Addrs, Name, Resolve, Resolving};
use laravel::http::client::reqwest::{Url, redirect};
use laravel::mail;
use laravel::prelude::*;
use laravel::str::{self, Ulid};
use laravel::validation::{InvalidInput, invalid};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Sha256;

use crate::access::{self, Told};
use crate::activity::{self, Event};
use crate::links::To;
use crate::mail::WebhookStopped;
use crate::reentry::Reentered;
use crate::{leaving, mfa, tenancy};

#[derive(Clone, Section)]
pub struct Webhooks {
    /// Whether an address may be inside our own network and without https:
    /// for a developer's machine alone (`production:check` refuses it).
    #[env("WEBHOOKS_ANYWHERE", default = false)]
    pub anywhere: bool,
}

/// What a secret starts with, as Standard Webhooks has it.
const SECRET_PREFIX: &str = "whsec_";

/// Minutes until it is tried again, after each time that failed: for nearly
/// two days.
const AGAIN_AFTER: [i64; 7] = [1, 5, 30, 2 * 60, 5 * 60, 10 * 60, 24 * 60];

/// How many addresses are told at once, and how long one may take in a run.
const AT_ONCE: usize = 20;
const A_RUN: std::time::Duration = std::time::Duration::from_secs(40);
/// How many are read at a time for one address.
const A_BATCH: i64 = 20;

/// How many days what was told, or never got through, is kept.
const KEPT_DAYS: i32 = 7;

const URL_NEEDED: &str = "Give the address the software listens on.";
const URL_HTTPS: &str = "Give an address that starts with https:// and names no port, such as https://accounting.example.com/recordant.";
const URL_PRIVATE: &str = "Give an address that can be reached from the internet.";
const EVENTS_NEEDED: &str = "Choose at least one thing it is told of.";
const CANNOT_READ: &str =
    "This connection can't read, so there is nothing it could be told. Make one that can.";
const NOT_WORKING: &str = "This connection no longer works.";

/// What software can be told of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
pub enum Kind {
    #[serde(rename = "document.filed")]
    DocumentFiled,
    /// Its details, or what it is linked to.
    #[serde(rename = "document.changed")]
    DocumentChanged,
    #[serde(rename = "document.moved")]
    DocumentMoved,
    #[serde(rename = "document.trashed")]
    DocumentTrashed,
    #[serde(rename = "document.restored")]
    DocumentRestored,
    #[serde(rename = "document.deleted")]
    DocumentDeleted,
    #[serde(rename = "version.added")]
    VersionAdded,
    #[serde(rename = "version.official")]
    VersionOfficial,
    #[serde(rename = "version.withdrawn")]
    VersionWithdrawn,
    #[serde(rename = "contact.added")]
    ContactAdded,
    #[serde(rename = "contact.changed")]
    ContactChanged,
    /// Or found to be the same as another.
    #[serde(rename = "contact.deleted")]
    ContactDeleted,
    #[serde(rename = "contact.restored")]
    ContactRestored,
    #[serde(rename = "project.added")]
    ProjectAdded,
    #[serde(rename = "project.changed")]
    ProjectChanged,
    #[serde(rename = "project.deleted")]
    ProjectDeleted,
    #[serde(rename = "project.restored")]
    ProjectRestored,
}

impl Kind {
    pub const ALL: [Self; 17] = [
        Self::DocumentFiled,
        Self::DocumentChanged,
        Self::DocumentMoved,
        Self::DocumentTrashed,
        Self::DocumentRestored,
        Self::DocumentDeleted,
        Self::VersionAdded,
        Self::VersionOfficial,
        Self::VersionWithdrawn,
        Self::ContactAdded,
        Self::ContactChanged,
        Self::ContactDeleted,
        Self::ContactRestored,
        Self::ProjectAdded,
        Self::ProjectChanged,
        Self::ProjectDeleted,
        Self::ProjectRestored,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::DocumentFiled => "document.filed",
            Self::DocumentChanged => "document.changed",
            Self::DocumentMoved => "document.moved",
            Self::DocumentTrashed => "document.trashed",
            Self::DocumentRestored => "document.restored",
            Self::DocumentDeleted => "document.deleted",
            Self::VersionAdded => "version.added",
            Self::VersionOfficial => "version.official",
            Self::VersionWithdrawn => "version.withdrawn",
            Self::ContactAdded => "contact.added",
            Self::ContactChanged => "contact.changed",
            Self::ContactDeleted => "contact.deleted",
            Self::ContactRestored => "contact.restored",
            Self::ProjectAdded => "project.added",
            Self::ProjectChanged => "project.changed",
            Self::ProjectDeleted => "project.deleted",
            Self::ProjectRestored => "project.restored",
        }
    }
}

/// What an event of the Activity log is to other software.
#[derive(Clone, Copy)]
struct Happened {
    kind: Kind,
    /// The Document, Contact or Project; of a Version, the Version, whose
    /// Document is looked up.
    of: Ulid,
    number: Option<i32>,
    /// Where a Document was that is gone.
    folder: Option<Ulid>,
}

const fn happened(event: &Event<'_>) -> Option<Happened> {
    let (kind, of) = match event {
        Event::DocumentFiled { document, .. } => (Kind::DocumentFiled, *document),
        Event::DetailsChanged { document, .. }
        | Event::DocumentLinked { document, .. }
        | Event::DocumentUnlinked { document, .. } => (Kind::DocumentChanged, *document),
        Event::DocumentMoved { document, .. } => (Kind::DocumentMoved, *document),
        Event::DocumentTrashed { document, trashed } => (
            if *trashed {
                Kind::DocumentTrashed
            } else {
                Kind::DocumentRestored
            },
            *document,
        ),
        Event::DocumentPermanentlyDeleted {
            document, folder, ..
        } => {
            return Some(Happened {
                kind: Kind::DocumentDeleted,
                of: *document,
                number: None,
                folder: Some(*folder),
            });
        }
        Event::VersionAdded {
            version, number, ..
        } => return Some(of_version(Kind::VersionAdded, *version, *number)),
        Event::VersionMarkedOfficial {
            version, number, ..
        } => return Some(of_version(Kind::VersionOfficial, *version, *number)),
        Event::VersionWithdrawn {
            version, number, ..
        } => return Some(of_version(Kind::VersionWithdrawn, *version, *number)),
        Event::ContactAdded { contact, .. } => (Kind::ContactAdded, *contact),
        Event::ContactChanged { contact, .. } => (Kind::ContactChanged, *contact),
        Event::ContactDeleted {
            contact, deleted, ..
        } => (
            if *deleted {
                Kind::ContactDeleted
            } else {
                Kind::ContactRestored
            },
            *contact,
        ),
        Event::ContactErased { contact } => (Kind::ContactDeleted, *contact),
        // The duplicate leaves the lists as a deleted one does.
        Event::Merged {
            to, merged, undone, ..
        } => (
            match (to, *undone) {
                (To::Contact, false) => Kind::ContactDeleted,
                (To::Contact, true) => Kind::ContactRestored,
                (To::Project, false) => Kind::ProjectDeleted,
                (To::Project, true) => Kind::ProjectRestored,
            },
            *merged,
        ),
        Event::ProjectAdded { project, .. } => (Kind::ProjectAdded, *project),
        Event::ProjectChanged { project, .. } => (Kind::ProjectChanged, *project),
        Event::ProjectDeleted { project, .. } => (Kind::ProjectDeleted, *project),
        Event::ProjectRestored { project, .. } => (Kind::ProjectRestored, *project),
        _ => return None,
    };
    Some(Happened {
        kind,
        of,
        number: None,
        folder: None,
    })
}

const fn of_version(kind: Kind, version: Ulid, number: i32) -> Happened {
    Happened {
        kind,
        of: version,
        number: Some(number),
        folder: None,
    }
}

/// Write down `event` for each address of the company that asked for it.
/// Whether it may be told there is asked when it is sent.
///
/// # Errors
///
/// Returns the database's error, so the change rolls back with it.
pub(crate) async fn wait(
    tx: &mut Transaction<'_>,
    company: Ulid,
    event: &Event<'_>,
) -> laravel::Result<()> {
    let Some(Happened {
        kind,
        of,
        number,
        folder,
    }) = happened(event)
    else {
        return Ok(());
    };
    let kind = kind.name();
    let asked = db::query!(
        tx,
        "SELECT connection_id FROM webhooks WHERE stopped_at IS NULL AND {kind} = ANY (events) ORDER BY connection_id"
    )
    .select_as::<(Ulid,)>()
    .await?;
    if asked.is_empty() {
        return Ok(());
    }
    // A Version goes by its Document and number, never by its key (D-158).
    let of = if number.is_some() {
        let document: Option<Ulid> =
            db::query!(tx, "SELECT document_id FROM versions WHERE id = {of}")
                .scalar()
                .await?;
        document.ok_or_else(|| laravel::Error::msg("a Version without its Document"))?
    } else {
        of
    };
    for (connection,) in asked {
        let id = str::ulid();
        db::query!(
            tx,
            "INSERT INTO webhook_events (company_id, id, connection_id, kind, subject_id, number, folder_id)
             VALUES ({company}, {id}, {connection}, {kind}, {of}, {number}, {folder})"
        )
        .insert()
        .await?;
    }
    Ok(())
}

/// Send what waits, in every company.
///
/// # Errors
///
/// When the database can't say in which. Trouble with one address is
/// reported and keeps no other from being told.
pub async fn send_due() -> laravel::Result<()> {
    let companies = db::query!("SELECT c AS id FROM companies_with_webhooks_due() c")
        .select_as::<(Ulid,)>()
        .await?;
    let mut addresses = Vec::new();
    for (company,) in companies {
        let due = tenancy::within(company, async |tx| {
            db::query!(
                tx,
                "SELECT DISTINCT connection_id FROM webhook_events
                 WHERE sent_at IS NULL AND gave_up_at IS NULL AND next_at <= now()"
            )
            .select_as::<(Ulid,)>()
            .await
        })
        .await?;
        addresses.extend(due.into_iter().map(|(connection,)| (company, connection)));
    }
    stream::iter(addresses)
        .for_each_concurrent(AT_ONCE, async |(company, connection)| {
            if let Err(error) = send_to(company, connection).await {
                laravel::report(error);
            }
        })
        .await;
    Ok(())
}

/// Where and with what a connection is told.
#[derive(db::FromRow)]
struct Address {
    url: String,
    secret: String,
}

async fn address_of(
    tx: &mut Transaction<'_>,
    connection: Ulid,
) -> laravel::Result<Option<Address>> {
    db::query!(
        tx,
        "SELECT url, secret FROM webhooks WHERE connection_id = {connection} AND stopped_at IS NULL"
    )
    .select_one_as::<Address>()
    .await
}

/// Tell one address what waits for it, oldest first, until all is told, one
/// is not taken, or its time is up. Whatever is left waits for the next run,
/// so an address that is down is asked once a minute, not once for each.
async fn send_to(company: Ulid, connection: Ulid) -> laravel::Result<()> {
    let started = Instant::now();
    loop {
        let read = tenancy::within(company, async |tx| {
            let Some(address) = address_of(tx, connection).await? else {
                return Ok(None);
            };
            let waiting = access::to_tell_software(tx, connection, A_BATCH).await?;
            Ok(Some((address, waiting)))
        })
        .await?;
        let Some((address, waiting)) = read else {
            return Ok(());
        };
        if waiting.is_empty() {
            return Ok(());
        }
        for one in waiting {
            if !one.may {
                drop_one(company, one.id).await?;
                continue;
            }
            let answer = post(&address, one.id, &body_of(&one)).await?;
            keep_answer(company, connection, &one, answer).await?;
            if !answer.taken() || started.elapsed() > A_RUN {
                return Ok(());
            }
        }
    }
}

/// What is sent: what happened, when, and to what.
fn body_of(one: &Told) -> Value {
    let of = one.kind.split('.').next().unwrap_or_default();
    let data = match (of, one.number) {
        ("version", Some(number)) => json!({ "document": one.subject, "version": number }),
        _ => json!({ of: one.subject }),
    };
    json!({ "type": one.kind, "timestamp": one.at, "data": data })
}

async fn drop_one(company: Ulid, id: Ulid) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        db::query!(tx, "DELETE FROM webhook_events WHERE id = {id}")
            .delete()
            .await
    })
    .await?;
    Ok(())
}

/// What came back: a status of HTTP, or 0 when nothing did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Answer(pub i32);

impl Answer {
    const NONE: Self = Self(0);

    #[must_use]
    pub fn taken(self) -> bool {
        (200..300).contains(&self.0)
    }

    /// It says that it is gone for good, and wants no more.
    fn gone(self) -> bool {
        self.0 == 410
    }
}

/// Keep what came back, when to try again, and whether to give up.
async fn keep_answer(
    company: Ulid,
    connection: Ulid,
    one: &Told,
    answer: Answer,
) -> laravel::Result<()> {
    let (id, status, taken) = (one.id, answer.0, answer.taken());
    let again = usize::try_from(one.tries)
        .ok()
        .and_then(|tries| AGAIN_AFTER.get(tries).copied());
    let stopped = tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "UPDATE webhook_events
             SET tries = tries + 1,
                 sent_at = CASE WHEN {taken} THEN now() END,
                 gave_up_at = CASE WHEN NOT {taken} AND {again}::bigint IS NULL THEN now() END,
                 next_at = now() + coalesce({again}::bigint, 0) * interval '1 minute'
             WHERE id = {id}"
        )
        .update()
        .await?;
        let silent: Option<bool> = db::query!(
            tx,
            "UPDATE webhooks
             SET answered = {status}, answered_at = now(),
                 failing_since = CASE WHEN {taken} THEN NULL WHEN failing_since IS NULL THEN now() ELSE failing_since END
             WHERE connection_id = {connection} AND stopped_at IS NULL
             RETURNING coalesce(failing_since < now() - interval '1 day', false)"
        )
        .scalar()
        .await?;
        // One that is never taken while others are is given up alone.
        let silent = again.is_none() && silent.unwrap_or_default();
        if taken || !(answer.gone() || silent) {
            return Ok(None);
        }
        stop(tx, company, connection).await
    })
    .await?;
    if let Some((to, email)) = stopped {
        let name = email.name.clone();
        mail::to((to.as_str(), name.as_str())).queue(email).await?;
    }
    Ok(())
}

#[derive(db::FromRow)]
struct Maker {
    email: String,
    name: String,
    company: String,
    connection: String,
}

/// Tell the address no more, and give what its maker is told of that.
async fn stop(
    tx: &mut Transaction<'_>,
    company: Ulid,
    connection: Ulid,
) -> laravel::Result<Option<(String, WebhookStopped)>> {
    let stopped = db::query!(
        tx,
        "UPDATE webhooks SET stopped_at = now() WHERE connection_id = {connection} AND stopped_at IS NULL"
    )
    .update()
    .await?;
    if stopped == 0 {
        return Ok(None);
    }
    forget_waiting(tx, connection).await?;
    let maker = db::query!(
        tx,
        "SELECT u.email, u.name, c.name AS company, k.name AS connection
         FROM connections k JOIN users u ON u.id = k.user_id JOIN companies c ON c.id = k.company_id
         WHERE k.id = {connection}"
    )
    .select_one_as::<Maker>()
    .await?;
    let Some(maker) = maker else {
        return Ok(None);
    };
    let event = Event::WebhookStopped {
        connection,
        name: &maker.connection,
    };
    activity::record(tx, company, None, &event).await?;
    let email = WebhookStopped {
        name: maker.name,
        company: maker.company,
        connection: maker.connection,
        url: format!("{}/connections", laravel::config().app.url),
    };
    Ok(Some((maker.email, email)))
}

async fn forget_waiting(tx: &mut Transaction<'_>, connection: Ulid) -> laravel::Result<()> {
    db::query!(
        tx,
        "DELETE FROM webhook_events WHERE connection_id = {connection} AND sent_at IS NULL"
    )
    .delete()
    .await?;
    Ok(())
}

/// Remove what is old in every company: what was told, and what waited for a
/// connection that does not work.
///
/// # Errors
///
/// Returns the database's error.
pub async fn forget_old() -> laravel::Result<()> {
    let companies = db::query!("SELECT id FROM console_companies() WHERE deleted_at IS NULL")
        .select_as::<(Ulid,)>()
        .await?;
    for (company,) in companies {
        tenancy::within(company, async |tx| {
            db::query!(
                tx,
                "DELETE FROM webhook_events WHERE created_at < now() - {KEPT_DAYS} * interval '1 day'"
            )
            .delete()
            .await
        })
        .await?;
    }
    Ok(())
}

/// Send `body` as message `id`, signed, and give what came back.
///
/// # Errors
///
/// When the secret cannot be read, or this server cannot send at all. That
/// nobody answers is an answer: [`Answer::NONE`].
async fn post(address: &Address, id: Ulid, body: &Value) -> laravel::Result<Answer> {
    let anywhere = laravel::config().section::<Webhooks>().anywhere;
    // It was looked at when it was given; the rules may be stricter by now.
    let Ok(url) = checked(&address.url, anywhere) else {
        return Ok(Answer::NONE);
    };
    let secret: String = crypt::decrypt_string(&address.secret)?;
    let at = mfa::now();
    let body = body.to_string();
    let signature = sign(&secret, &id.to_string(), at, &body)?;
    let client: &Client = if anywhere { &OPEN } else { &GUARDED };
    let answer = client
        .post(url.as_str())
        .header("webhook-id", id.to_string())
        .header("webhook-timestamp", at.to_string())
        .header("webhook-signature", signature)
        .body(body, "application/json")
        // Its status is all we read: whatever follows is left unread.
        .stream()
        .await;
    Ok(answer.map_or(Answer::NONE, |answer| {
        Answer(i32::from(answer.status().as_u16()))
    }))
}

/// The signature of a message, as Standard Webhooks has it.
///
/// # Errors
///
/// When `secret` is none of ours.
fn sign(secret: &str, id: &str, at: u64, body: &str) -> laravel::Result<String> {
    let key = secret
        .strip_prefix(SECRET_PREFIX)
        .and_then(|key| STANDARD.decode(key).ok())
        .ok_or_else(|| laravel::Error::msg("a webhook's secret is not one"))?;
    let mut mac = Hmac::<Sha256>::new_from_slice(&key)
        .map_err(|_| laravel::Error::msg("a webhook's secret has the wrong length"))?;
    mac.update(format!("{id}.{at}.{body}").as_bytes());
    Ok(format!(
        "v1,{}",
        STANDARD.encode(mac.finalize().into_bytes())
    ))
}

fn new_secret() -> String {
    // 32 letters and digits: 190 bits that nobody can guess.
    format!("{SECRET_PREFIX}{}", STANDARD.encode(str::random(32)))
}

static GUARDED: LazyLock<Client> = LazyLock::new(|| {
    client().configure_transport(|transport| transport.dns_resolver(Arc::new(PublicOnly)))
});
static OPEN: LazyLock<Client> = LazyLock::new(client);

fn client() -> Client {
    Client::new()
        .timeout(10.seconds())
        .connect_timeout(5.seconds())
        .user_agent("Recordant-Webhooks/1")
        .configure_transport(|transport| {
            transport
                .redirect(redirect::Policy::none())
                // Through a proxy, the proxy would look the name up.
                .no_proxy()
        })
}

/// Looks a name up as always and gives only the addresses outside: a name is
/// whoever owns it's to point anywhere, and to change between two looks.
struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|address| is_public(address.ip()))
                .collect();
            if found.is_empty() {
                return Err("the name leads to no public address".into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

/// Whether `ip` is of the internet, and not of a network of ours, of this
/// computer, or set aside for something else (RFC 6890).
#[must_use]
pub const fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => is_public_v4(ip),
        IpAddr::V6(ip) => is_public_v6(ip),
    }
}

const fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        // This network, a provider's own, tests between networks, and what
        // is kept for later, with every multicast address below it.
        || a == 0
        || (a == 100 && b >= 64 && b < 128)
        || (a == 192 && b == 0 && c == 0)
        || (a == 192 && b == 88 && c == 99)
        || (a == 198 && (b == 18 || b == 19))
        || a >= 224)
}

const fn is_public_v6(ip: Ipv6Addr) -> bool {
    let [a, b, ..] = ip.segments();
    // Only 2000::/3 is given out. In it, those that carry an address of
    // version 4 (Teredo, 6to4) could carry one of ours.
    a & 0xe000 == 0x2000
        && !(a == 0x2001 && b < 0x0200)
        && !(a == 0x2001 && b == 0x0db8)
        && a != 0x2002
        && !(a == 0x3fff && b < 0x1000)
}

/// `typed` as an address we would send to, or what is wrong with it.
fn checked(typed: &str, anywhere: bool) -> Result<Url, &'static str> {
    let url = Url::parse(typed).map_err(|_| URL_HTTPS)?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(URL_HTTPS);
    }
    if anywhere && matches!(url.scheme(), "http" | "https") {
        return Ok(url);
    }
    // `port` is empty for the usual one.
    if url.scheme() != "https" || url.port().is_some() {
        return Err(URL_HTTPS);
    }
    let host = url.host_str().unwrap_or_default();
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    let public = match bare.parse::<IpAddr>() {
        Ok(ip) => is_public(ip),
        Err(_) => host.contains('.') && !host.ends_with(".localhost") && !host.ends_with(".local"),
    };
    if public { Ok(url) } else { Err(URL_PRIVATE) }
}

/// An address and what is told there, as typed.
#[laravel::input]
#[validate(authenticated)]
pub struct Typed {
    #[serde(default)]
    #[validate(max_length(1000))]
    url: Option<String>,
    #[serde(default)]
    #[validate(max_items(50))]
    events: Vec<Kind>,
}

#[derive(db::FromRow)]
struct Own {
    name: String,
    works: bool,
    reads: bool,
    has: bool,
}

/// The connection `id` of `user`, held until this transaction ends.
async fn own(tx: &mut Transaction<'_>, user: i64, id: Ulid) -> laravel::Result<Own> {
    let own = db::query!(
        tx,
        "SELECT k.name, k.ended_at IS NULL AND k.expires_at > now() AS works, 'read' = ANY (k.scopes) AS reads,
                EXISTS (SELECT 1 FROM webhooks w WHERE w.company_id = k.company_id AND w.connection_id = k.id) AS has
         FROM connections k WHERE k.id = {id} AND k.user_id = {user} FOR UPDATE OF k"
    )
    .select_one_as::<Own>()
    .await?;
    own.ok_or_else(|| laravel::abort_with(404, "Not found"))
}

/// Set where `user`'s connection `id` is told, and of what. Gives the secret
/// when it is new: this is the one time it is there to be read.
///
/// # Errors
///
/// 404 for a connection that is not theirs; a form error for what does not
/// fit, or for one that cannot read or no longer works; or the database's
/// error.
pub async fn set(
    _reentered: &Reentered,
    company: Ulid,
    user: i64,
    id: Ulid,
    typed: &Typed,
) -> laravel::Result<Option<String>> {
    let mut errors = InvalidInput::new();
    let url = typed.url.as_deref().map(str::trim).unwrap_or_default();
    let anywhere = laravel::config().section::<Webhooks>().anywhere;
    let checked = if url.is_empty() {
        Err(URL_NEEDED)
    } else if url.len() > 500 {
        Err(URL_HTTPS)
    } else {
        checked(url, anywhere)
    };
    let url = match checked {
        Ok(url) => url.to_string(),
        Err(wrong) => {
            errors.add("url", wrong);
            String::new()
        }
    };
    let events: Vec<&str> = Kind::ALL
        .into_iter()
        .filter(|kind| typed.events.contains(kind))
        .map(Kind::name)
        .collect();
    if events.is_empty() {
        errors.add("events", EVENTS_NEEDED);
    }
    if !errors.is_empty() {
        return Err(errors.into());
    }
    let listed = events.join(",");
    let secret = new_secret();
    let sealed = crypt::encrypt_string(&secret)?;
    tenancy::within(company, async |tx| {
        let own = own(tx, user, id).await?;
        if !own.works {
            invalid!(url => NOT_WORKING);
        }
        if !own.reads {
            invalid!(events => CANNOT_READ);
        }
        if leaving::since(tx, company).await?.is_some() {
            invalid!(leaving => leaving::read_only());
        }
        if own.has {
            // A new start for one that was stopped, too.
            db::query!(
                tx,
                "UPDATE webhooks SET url = {url}, events = string_to_array({listed}, ','), updated_at = now(),
                        answered = NULL, answered_at = NULL, failing_since = NULL, stopped_at = NULL
                 WHERE connection_id = {id}"
            )
            .update()
            .await?;
        } else {
            db::query!(
                tx,
                "INSERT INTO webhooks (company_id, connection_id, url, events, secret)
                 VALUES ({company}, {id}, {url}, string_to_array({listed}, ','), {sealed})"
            )
            .insert()
            .await?;
        }
        let event = Event::WebhookSet {
            connection: id,
            name: &own.name,
            url: &url,
            events: &events,
        };
        activity::record(tx, company, Some(user), &event).await?;
        Ok((!own.has).then_some(secret))
    })
    .await
}

/// Give `user`'s connection `id` another secret. The old one signs nothing
/// from now on.
///
/// # Errors
///
/// 404 when it is not theirs or is told nothing, or the database's error.
pub async fn another_secret(
    _reentered: &Reentered,
    company: Ulid,
    user: i64,
    id: Ulid,
) -> laravel::Result<String> {
    let secret = new_secret();
    let sealed = crypt::encrypt_string(&secret)?;
    tenancy::within(company, async |tx| {
        let own = own(tx, user, id).await?;
        if !own.has {
            laravel::abort!(404)
        }
        db::query!(
            tx,
            "UPDATE webhooks SET secret = {sealed}, updated_at = now() WHERE connection_id = {id}"
        )
        .update()
        .await?;
        let event = Event::WebhookSecretChanged {
            connection: id,
            name: &own.name,
        };
        activity::record(tx, company, Some(user), &event).await
    })
    .await?;
    Ok(secret)
}

/// Tell connection `id` nothing any more: `user`'s own, or any for an `admin`.
///
/// # Errors
///
/// 404 when it is neither or is told nothing, or the database's error.
pub async fn remove(company: Ulid, user: i64, admin: bool, id: Ulid) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        let name: Option<String> = db::query!(
            tx,
            "SELECT name FROM connections WHERE id = {id} AND (user_id = {user} OR {admin}) FOR UPDATE"
        )
        .scalar()
        .await?;
        let Some(name) = name else {
            laravel::abort!(404)
        };
        if !forget(tx, id).await? {
            laravel::abort!(404)
        }
        let event = Event::WebhookRemoved {
            connection: id,
            name: &name,
        };
        activity::record(tx, company, Some(user), &event).await
    })
    .await
}

/// Forget the address of connection `id` and what waits for it. Whether
/// there was one.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn forget(tx: &mut Transaction<'_>, id: Ulid) -> laravel::Result<bool> {
    let gone = db::query!(tx, "DELETE FROM webhooks WHERE connection_id = {id}")
        .delete()
        .await?;
    Ok(gone > 0)
}

/// Send a message that says nothing to the address of `user`'s connection
/// `id`, now, and give what came back.
///
/// # Errors
///
/// 404 when it is not theirs or is told nothing, or the database's error.
pub async fn test(company: Ulid, user: i64, id: Ulid) -> laravel::Result<Answer> {
    let address = tenancy::within(company, async |tx| {
        own(tx, user, id).await?;
        db::query!(
            tx,
            "SELECT url, secret FROM webhooks WHERE connection_id = {id}"
        )
        .select_one_as::<Address>()
        .await
    })
    .await?;
    let Some(address) = address else {
        laravel::abort!(404)
    };
    let at = laravel::now().timestamp().strftime("%Y-%m-%dT%H:%M:%SZ");
    let body = json!({ "type": "webhook.test", "timestamp": at.to_string(), "data": {} });
    post(&address, str::ulid(), &body).await
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    #[test]
    fn only_the_internet_is_public() {
        for inside in [
            "0.0.0.0",
            "10.0.0.1",
            "100.64.0.1",
            "100.127.255.255",
            "127.0.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.0.0.8",
            "192.0.2.1",
            "192.88.99.1",
            "192.168.1.1",
            "198.18.0.1",
            "198.19.255.255",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:127.0.0.1",
            "::ffff:8.8.8.8",
            "64:ff9b::7f00:1",
            "fc00::1",
            "fd00:ec2::254",
            "fe80::1",
            "ff02::1",
            "2001::1",
            "2001:1ff:ffff::1",
            "2001:db8::1",
            "2002:7f00:1::1",
            "3fff::1",
            "3fff:fff::1",
        ] {
            assert!(!is_public(inside.parse().expect("an address")), "{inside}");
        }
        for outside in [
            "1.1.1.1",
            "100.63.255.255",
            "100.128.0.1",
            "172.32.0.1",
            "192.0.1.1",
            "192.88.98.1",
            "192.167.0.1",
            "198.17.0.1",
            "198.20.0.1",
            "223.255.255.255",
            "2001:200::1",
            "2001:db9::1",
            "2003::1",
            "2606:4700::1111",
            "3fff:1000::1",
        ] {
            assert!(is_public(outside.parse().expect("an address")), "{outside}");
        }
    }

    #[test]
    fn an_address_is_of_the_internet_and_the_usual_port() {
        assert!(checked("https://books.example.com/hook?of=1", false).is_ok());
        assert!(checked("https://books.example.com:443/", false).is_ok());
        assert!(checked("https://1.1.1.1/", false).is_ok());
        for wrong in [
            "http://books.example.com/",
            "https://books.example.com:444/",
            "https://user@books.example.com/",
            "https://:word@books.example.com/",
            "file:///etc/passwd",
            "nothing",
        ] {
            assert_eq!(checked(wrong, false), Err(URL_HTTPS), "{wrong}");
        }
        for inside in [
            "https://localhost/",
            "https://app.localhost/",
            "https://printer.local/",
            "https://database/",
            "https://10.0.0.1/",
            "https://0x7f.1/",
            "https://[fd00::1]/",
        ] {
            assert_eq!(checked(inside, false), Err(URL_PRIVATE), "{inside}");
        }
        // On a developer's machine.
        assert!(checked("http://127.0.0.1:9000/hook", true).is_ok());
        assert!(checked("ftp://127.0.0.1/", true).is_err());
    }

    #[tokio::test]
    async fn a_name_that_leads_inside_leads_nowhere() {
        let name = "localhost".parse::<Name>().expect("a name");
        assert!(PublicOnly.resolve(name).await.is_err());
    }

    /// What one of our clients gets from a server on this computer that sends
    /// everyone on to another page of its own, and what the server was asked.
    async fn sent_on(client: &Client, host: &str) -> (Option<u16>, Vec<String>) {
        let server = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a port");
        let port = server.local_addr().expect("its address").port();
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let heard = Arc::clone(&asked);
        let serving = tokio::spawn(async move {
            while let Ok((mut one, _)) = server.accept().await {
                let mut said = vec![0; 4096];
                let length = one.read(&mut said).await.unwrap_or_default();
                heard
                    .lock()
                    .expect("the list")
                    .push(String::from_utf8_lossy(&said[..length]).into_owned());
                let on = "HTTP/1.1 302 Found\r\nlocation: /elsewhere\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
                one.write_all(on.as_bytes()).await.expect("an answer");
            }
        });
        let answer = client.post(format!("http://{host}:{port}/hook")).await;
        serving.abort();
        let asked = asked.lock().expect("the list").clone();
        (answer.ok().map(|answer| answer.status().as_u16()), asked)
    }

    /// Whoever is told could send us on to an address of ours, or give its own
    /// name such an address: neither is followed.
    #[laravel::test]
    async fn nobody_sends_us_inside() {
        // The client is the framework’s, and works in the application alone.
        crate::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .create()
            .scope(async || {
                let (answer, asked) = sent_on(&OPEN, "localhost").await;
                assert_eq!(answer, Some(302));
                assert_eq!(asked.len(), 1, "{asked:?}");
                assert!(asked[0].starts_with("POST /hook HTTP/1.1"), "{asked:?}");
                assert!(asked[0].contains("user-agent: Recordant-Webhooks/1"));

                let (answer, asked) = sent_on(&GUARDED, "localhost").await;
                assert_eq!((answer, asked.len()), (None, 0));
            })
            .await;
    }

    /// Against the example that the libraries of Standard Webhooks are
    /// tested with.
    #[test]
    fn a_signature_is_as_the_standard_has_it() {
        let (secret, id, body) = (
            "whsec_MfKQ9r8GKYqrTwjUPD8ILPZIo2LaLaSw",
            "msg_p5jXN8AQM9LWM0D4loKWxJek",
            r#"{"test": 2432232314}"#,
        );
        assert_eq!(
            sign(secret, id, 1_614_265_330, body).expect("a signature"),
            "v1,g0hM9SsE+OTPJTGt/tmIKtSyZlE3uFJELVlNIOLJ1OE="
        );
        assert!(sign(&secret[6..], id, 1_614_265_330, body).is_err());
    }

    #[test]
    fn a_kind_is_sent_by_its_name() {
        for kind in Kind::ALL {
            assert_eq!(json!(kind), json!(kind.name()));
        }
    }
}
