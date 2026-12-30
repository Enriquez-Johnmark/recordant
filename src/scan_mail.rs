//! Scan-to-email (W10.4, D-256): a copier or a person sends files to the
//! company's own address, and they wait in someone's Inbox.
//!
//! - **The mail service puts each message in a bucket,** and the worker reads
//!   it there ([`take`]): no server of ours takes mail in. `message.rs` reads
//!   one, all of it untrusted.
//! - **One address for a company,** with a word nobody can guess, made by an
//!   admin. A message to no address that works is thrown away.
//! - **Approved senders alone.** Each is an address and the person in whose
//!   Inbox its files wait. From anyone else, or when it is not proven whom a
//!   message is from, it is held until an admin lets it in ([`let_in`]) or
//!   removes it. The database refuses any other way into the Inbox.
//! - **Each file is an ordinary upload** with the channel `email`, taken out
//!   of its message by the scan job ([`content`]) and checked like any other.
//!   The message goes once they are. What it says is never kept.

pub mod message;

use std::collections::HashMap;

use laravel::config::Section;
use laravel::db::{self, Transaction};
use laravel::mail;
use laravel::str::{self, Ulid};
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};

use crate::abilities::{self, Ability};
use crate::activity::{self, Event};
use crate::captures::Capture;
use crate::confidential;
use crate::jobs::{ScanUpload, TakeMail};
use crate::mail::MailHeld;
use crate::reentry::Reentered;
use crate::storage::{Folder, Storage};
use crate::tenancy;
use message::{MOST_FILES, Message};

/// How many senders a company may approve.
pub const MOST_SENDERS: i64 = 100;
/// How many days a held message waits for an admin, and how long the page
/// lists what is over.
pub const DAYS: i64 = 30;
/// How many new messages are read in one go, so that nobody's flood keeps the
/// files of others waiting for their checks.
const AT_ONCE: usize = 50;
/// How many the page lists.
const LISTED: i64 = 200;

const NOT_AN_ADDRESS: &str = "Enter an email address, such as copier@example.com.";
const OUR_OWN: &str =
    "This address is one of Recordant’s own. Enter the one the copier sends from.";
const APPROVED_ALREADY: &str = "This sender is approved already.";
const TOO_MANY: &str = "You can approve at most 100 senders. Remove one first.";
const NOT_SOMEONE: &str = "Choose someone who works here.";
const NOT_PROVEN: &str =
    "This message may not be from that address, so it can’t be approved here. Let it in without.";
/// Why a file of a message is refused whose message is gone.
pub const GONE: &str = "The email it came in is no longer there. Send it again.";

/// Where mail is taken in. Without a domain nobody has an address.
#[derive(Clone, Section)]
pub struct ScanMail {
    /// What stands after the `@` of every company's address.
    #[env("SCAN_MAIL_DOMAIN")]
    pub domain: Option<String>,

    /// The name under which the mail service says what it found of a sender.
    #[env("SCAN_MAIL_CHECKED_BY", default = "amazonses.com")]
    pub checked_by: String,
}

impl ScanMail {
    /// The domain, when there is one.
    #[must_use]
    pub fn domain(&self) -> Option<&str> {
        self.domain.as_deref().filter(|domain| !domain.is_empty())
    }
}

/// What the setting says now.
fn domain() -> laravel::Result<String> {
    match laravel::config().section::<ScanMail>().domain() {
        Some(domain) => Ok(domain.to_lowercase()),
        None => laravel::abort!(404),
    }
}

/// A new word for an address: `scan-` and 12 letters and digits, none of
/// which is easily read as another.
fn word() -> String {
    let mut word = "scan-".to_owned();
    while word.len() < 17 {
        word.extend(
            str::random(40)
                .to_lowercase()
                .chars()
                .filter(|c| !"ilo01".contains(*c)),
        );
        word.truncate(17);
    }
    word
}

/// The page of a company's address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Page {
    pub address: Option<String>,
    pub senders: Vec<Approved>,
    /// In whose Inbox files can go.
    pub people: Vec<Person>,
    /// Held messages first, then what arrived in the last 30 days.
    pub messages: Vec<Listed>,
    pub most: i64,
}

/// An approved sender.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Approved {
    pub id: Ulid,
    pub email: String,
    pub to: String,
    /// Whether that person works here now.
    pub works: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Person {
    pub id: i64,
    pub name: String,
}

/// A message in the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Listed {
    pub id: Ulid,
    /// Whom it says it is from.
    pub from: Option<String>,
    pub proven: bool,
    pub files: i32,
    pub arrived_at: String,
    /// `held`, `let_in` until the worker took its files, `taken`, `nothing`
    /// or `removed`.
    pub state: String,
    pub why: Option<String>,
    pub to: Option<String>,
    pub to_id: Option<i64>,
    pub decided_by: Option<String>,
}

/// # Errors
///
/// 404 when no mail is taken in here, or the database's error.
pub async fn page(company: Ulid) -> laravel::Result<Page> {
    let domain = domain()?;
    tenancy::within(company, async |tx| {
        let word: Option<String> =
            db::query!(tx, "SELECT word FROM mail_addresses WHERE ended_at IS NULL")
                .scalar()
                .await?;
        let senders = db::query!(
            tx,
            "SELECT s.id, s.email, u.name AS to, mail_goes_to(s.email) IS NOT NULL AS works
             FROM mail_senders s JOIN users u ON u.id = s.user_id
             ORDER BY s.email"
        )
        .select_as::<Approved>()
        .await?;
        let messages = db::query!(
            tx,
            "SELECT m.id, m.from_email AS from, m.proven, m.files,
                    to_char(m.arrived_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS arrived_at,
                    m.state, m.why, u.name AS to, coalesce(m.user_id, s.user_id) AS to_id, d.name AS decided_by
             FROM mail_messages m
             LEFT JOIN mail_senders s ON s.company_id = m.company_id AND s.email = m.from_email
             LEFT JOIN users u ON u.id = m.user_id
             LEFT JOIN users d ON d.id = m.decided_by
             WHERE m.state = 'held' OR m.arrived_at > now() - {DAYS} * interval '1 day'
             ORDER BY m.state <> 'held', m.arrived_at DESC, m.id DESC
             LIMIT {LISTED}"
        )
        .select_as::<Listed>()
        .await?;
        Ok(Page {
            address: word.map(|word| format!("{word}@{domain}")),
            senders,
            people: people(tx).await?,
            messages,
            most: MOST_SENDERS,
        })
    })
    .await
}

/// How many messages wait for an admin of `tx`'s company.
///
/// # Errors
///
/// Returns the database's error.
pub async fn held(tx: &mut Transaction<'_>) -> laravel::Result<i64> {
    let held = db::query!(
        tx,
        "SELECT count(*) FROM mail_messages m WHERE m.state = 'held'"
    )
    .scalar::<i64>()
    .await?;
    Ok(held.unwrap_or_default())
}

async fn people(tx: &mut Transaction<'_>) -> laravel::Result<Vec<Person>> {
    db::query!(
        tx,
        "SELECT u.id, u.name FROM memberships m
         JOIN users u ON u.id = m.user_id
         JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
         WHERE m.deactivated_at IS NULL AND r.abilities @> ARRAY['use']::text[]
         ORDER BY lower(u.name), u.id"
    )
    .select_as::<Person>()
    .await
}

/// Whether files can wait in the Inbox of `user`.
async fn can_have(tx: &mut Transaction<'_>, user: i64) -> laravel::Result<bool> {
    let there = db::query!(
        tx,
        "SELECT EXISTS (
             SELECT 1 FROM memberships m
             JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
             WHERE m.user_id = {user} AND m.deactivated_at IS NULL AND r.abilities @> ARRAY['use']::text[])"
    )
    .scalar::<bool>()
    .await?;
    Ok(there == Some(true))
}

/// Give `company` an address, in place of the one it has: that one stops at
/// once.
///
/// # Errors
///
/// 403 when `actor` is not a company admin, 404 when no mail is taken in
/// here, or the database's error.
pub async fn make_address(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
) -> laravel::Result<()> {
    domain()?;
    let (id, word) = (str::ulid(), word());
    abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
        // One at a time, or the second would find an address there.
        db::query!(
            tx,
            "SELECT 1 FROM companies WHERE id = {company} FOR NO KEY UPDATE"
        )
        .select()
        .await?;
        let ended = end_there(tx).await?;
        db::query!(
            tx,
            "INSERT INTO mail_addresses (company_id, id, word, made_by) VALUES ({company}, {id}, {word}, {actor})"
        )
        .insert()
        .await?;
        let event = Event::MailAddressMade { again: ended > 0 };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

async fn end_there(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    db::query!(
        tx,
        "UPDATE mail_addresses SET ended_at = now() WHERE ended_at IS NULL"
    )
    .update()
    .await
}

/// Take the company's address away: what is sent to it from then on is thrown
/// away.
///
/// # Errors
///
/// 403 when `actor` is not a company admin, 404 when there is none, or the
/// database's error.
pub async fn end_address(company: Ulid, actor: i64) -> laravel::Result<()> {
    abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
        if end_there(tx).await? == 0 {
            laravel::abort!(404);
        }
        activity::record(tx, company, Some(actor), &Event::MailAddressEnded).await
    })
    .await
}

/// A sender to approve, as typed.
#[laravel::input]
#[validate(authenticated)]
pub struct NewSender {
    #[serde(default)]
    #[validate(max_length(300))]
    email: Option<String>,
    #[serde(default)]
    user: Option<i64>,
}

/// Approve a sender, whose files wait in someone's Inbox from then on.
///
/// # Errors
///
/// 403 when `actor` is not a company admin, a form error for what does not
/// fit, or the database's error.
pub async fn approve(company: Ulid, actor: i64, typed: &NewSender) -> laravel::Result<()> {
    let domain = domain()?;
    let Some(email) = message::tidy(typed.email.as_deref().unwrap_or_default()) else {
        invalid!(email => NOT_AN_ADDRESS);
    };
    if email.ends_with(&format!("@{domain}")) {
        invalid!(email => OUR_OWN);
    }
    let user = typed.user.unwrap_or_default();
    abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
        if !can_have(tx, user).await? {
            invalid!(user => NOT_SOMEONE);
        }
        if !add_sender(tx, company, actor, &email, user).await? {
            invalid!(email => APPROVED_ALREADY);
        }
        Ok(())
    })
    .await
}

/// Approve `email` for the Inbox of `user`. False when it is there already.
async fn add_sender(
    tx: &mut Transaction<'_>,
    company: Ulid,
    actor: i64,
    email: &str,
    user: i64,
) -> laravel::Result<bool> {
    // One at a time, so that `MOST_SENDERS` holds.
    db::query!(
        tx,
        "SELECT 1 FROM companies WHERE id = {company} FOR NO KEY UPDATE"
    )
    .select()
    .await?;
    let id = str::ulid();
    let added = db::query!(
        tx,
        "INSERT INTO mail_senders (company_id, id, email, user_id, created_by)
         VALUES ({company}, {id}, {email}, {user}, {actor})
         ON CONFLICT (company_id, email) DO NOTHING"
    )
    .update()
    .await?;
    if added == 0 {
        return Ok(false);
    }
    let there: Option<i64> = db::query!(tx, "SELECT count(*) FROM mail_senders")
        .scalar()
        .await?;
    if there.unwrap_or_default() > MOST_SENDERS {
        invalid!(email => TOO_MANY);
    }
    let event = Event::MailSenderApproved {
        sender: id,
        email,
        person: user,
    };
    activity::record(tx, company, Some(actor), &event).await?;
    Ok(true)
}

/// Take back that a sender is approved. What they sent stays.
///
/// # Errors
///
/// 403 when `actor` is not a company admin, 404 for one that is not there, or
/// the database's error.
pub async fn remove_sender(company: Ulid, actor: i64, id: Ulid) -> laravel::Result<()> {
    abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
        let gone = db::query!(
            tx,
            "DELETE FROM mail_senders WHERE id = {id} RETURNING email, user_id"
        )
        .select()
        .await?;
        let Some(row) = gone.first() else {
            laravel::abort!(404)
        };
        let (email, person): (String, i64) = (row.try_get("email")?, row.try_get("user_id")?);
        let event = Event::MailSenderRemoved {
            sender: id,
            email: &email,
            person,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// Where the files of a held message go, as chosen.
#[laravel::input]
#[validate(authenticated)]
pub struct LettingIn {
    #[serde(default)]
    user: Option<i64>,
    /// Approve its sender too, for this Inbox.
    #[serde(default)]
    approve: bool,
}

/// Let a held message in: the worker takes its files, which are checked and
/// then wait in someone's Inbox.
///
/// # Errors
///
/// 403 when `actor` is not a company admin, 404 for a message that is not
/// held, a form error for what does not fit, or the database's error.
pub async fn let_in(
    company: Ulid,
    actor: i64,
    id: Ulid,
    chosen: &LettingIn,
) -> laravel::Result<()> {
    let user = chosen.user.unwrap_or_default();
    abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
        let found = db::query!(
            tx,
            "SELECT m.from_email, m.proven FROM mail_messages m WHERE m.id = {id} AND m.state = 'held' FOR UPDATE"
        )
        .select_one_as::<(Option<String>, bool)>()
        .await?;
        let Some((from, proven)) = found else {
            laravel::abort!(404)
        };
        if !can_have(tx, user).await? {
            invalid!(user => NOT_SOMEONE);
        }
        if chosen.approve {
            let Some(from) = from.filter(|_| proven) else {
                invalid!(approve => NOT_PROVEN);
            };
            add_sender(tx, company, actor, &from, user).await?;
        }
        db::query!(
            tx,
            "UPDATE mail_messages SET state = 'let_in', user_id = {user}, decided_by = {actor}, decided_at = now()
             WHERE id = {id}"
        )
        .update()
        .await?;
        let event = Event::MailLetIn {
            mail: id,
            person: user,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        // At once, and otherwise with the next look.
        TakeMail {}.dispatch().await?;
        Ok(())
    })
    .await
}

/// Remove a held message, with its files.
///
/// # Errors
///
/// 403 when `actor` is not a company admin, 404 for a message that is not
/// held, or the database's error.
pub async fn remove(company: Ulid, actor: i64, id: Ulid) -> laravel::Result<()> {
    abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
        let removed = db::query!(
            tx,
            "UPDATE mail_messages SET state = 'removed', decided_by = {actor}, decided_at = now()
             WHERE id = {id} AND state = 'held'"
        )
        .update()
        .await?;
        if removed == 0 {
            laravel::abort!(404);
        }
        activity::record(tx, company, Some(actor), &Event::MailRemoved { mail: id }).await
    })
    .await
}

/// Remove what was held for 30 days, and take the sender's address from each
/// message that is over for as long and of which nothing is here any more:
/// until then it says who sent a file. Gives how many were removed.
///
/// # Errors
///
/// Returns the database's error.
pub async fn forget(company: Ulid) -> laravel::Result<usize> {
    tenancy::within(company, async |tx| {
        let removed = db::query!(
            tx,
            "UPDATE mail_messages SET state = 'removed', decided_at = now()
             WHERE state = 'held' AND arrived_at <= now() - {DAYS} * interval '1 day'
             RETURNING id"
        )
        .select_as::<(Ulid,)>()
        .await?;
        for (mail,) in &removed {
            activity::record(tx, company, None, &Event::MailRemoved { mail: *mail }).await?;
        }
        // Let in, and the file of the message was not there, as after a
        // restore from backup.
        db::query!(
            tx,
            "UPDATE mail_messages SET state = 'nothing', why = 'gone'
             WHERE state = 'let_in' AND decided_at <= now() - interval '2 days'"
        )
        .update()
        .await?;
        db::query!(
            tx,
            "UPDATE mail_messages m SET from_email = NULL
             WHERE m.from_email IS NOT NULL AND m.state NOT IN ('held', 'let_in')
               AND coalesce(m.decided_at, m.arrived_at) <= now() - {DAYS} * interval '1 day'
               AND NOT EXISTS (SELECT 1 FROM uploads u
                               WHERE u.company_id = m.company_id AND u.channel = 'email' AND u.sent_from = m.id
                                 AND u.status IN ('quarantined', 'held'))
               AND NOT EXISTS (SELECT 1 FROM versions v
                               WHERE v.company_id = m.company_id AND v.channel = 'email' AND v.sent_from = m.id)"
        )
        .update()
        .await?;
        Ok(removed.len())
    })
    .await
}

/// Tell the admins of `company` that messages are held, once a day at most.
/// The email says how many and names no sender: anyone may have written that
/// name.
///
/// # Errors
///
/// Returns the database's or the queue's error; the next run tries again.
pub async fn tell(company: Ulid) -> laravel::Result<()> {
    let (count, admins, name) = tenancy::within(company, async |tx| {
        let count: Option<i64> = db::query!(
            tx,
            "SELECT count(*) FROM mail_messages m
             WHERE m.state = 'held' AND m.told_at IS NULL
               AND NOT EXISTS (SELECT 1 FROM mail_messages o WHERE o.told_at > now() - interval '1 day')"
        )
        .scalar()
        .await?;
        let count = count.unwrap_or_default();
        if count == 0 {
            return Ok((0, Vec::new(), String::new()));
        }
        let name: Option<String> = db::query!(tx, "SELECT name FROM companies").scalar().await?;
        Ok((count, confidential::admins(tx).await?, name.unwrap_or_default()))
    })
    .await?;
    if count == 0 {
        return Ok(());
    }
    for person in admins {
        let email = MailHeld {
            name: person.name.clone(),
            company: name.clone(),
            count,
            url: format!("{}/scan-to-email", laravel::config().app.url),
        };
        mail::to((person.email.as_str(), person.name.as_str()))
            .queue(email)
            .await?;
    }
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "UPDATE mail_messages SET told_at = now() WHERE state = 'held' AND told_at IS NULL"
        )
        .update()
        .await?;
        Ok(())
    })
    .await
}

/// Whom each message is from, for the Activity log's words.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn names(tx: &mut Transaction<'_>) -> laravel::Result<Vec<(Ulid, String)>> {
    db::query!(
        tx,
        "SELECT id, from_email FROM mail_messages WHERE from_email IS NOT NULL ORDER BY id"
    )
    .select_as::<(Ulid, String)>()
    .await
}

/// The same, of those in which a Version of `document` came.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn names_on(
    tx: &mut Transaction<'_>,
    document: Ulid,
) -> laravel::Result<HashMap<Ulid, String>> {
    Ok(db::query!(
        tx,
        "SELECT DISTINCT m.id, m.from_email FROM versions v
         JOIN mail_messages m ON m.company_id = v.company_id AND m.id = v.sent_from
         WHERE v.document_id = {document} AND v.channel = 'email' AND m.from_email IS NOT NULL"
    )
    .select_as::<(Ulid, String)>()
    .await?
    .into_iter()
    .collect())
}

/// An approved sender, or messages from one address, that name someone
/// (W11.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, db::FromRow)]
pub struct Naming {
    pub email: String,
    pub approved: bool,
    pub messages: i64,
}

/// The addresses with a name by `naming` in them.
///
/// # Errors
///
/// Returns the database's error.
pub async fn naming(
    tx: &mut Transaction<'_>,
    naming: &str,
    most: i64,
) -> laravel::Result<Vec<Naming>> {
    db::query!(
        tx,
        "WITH looked_for AS MATERIALIZED (
             SELECT string_agg('(' || n.word || ')', ' | ')::tsquery AS words
             FROM jsonb_array_elements_text({naming}::jsonb) AS n (word)
         ), found AS (
             SELECT m.from_email AS email, false AS approved, 1 AS messages FROM mail_messages m
             WHERE m.words @@ (SELECT words FROM looked_for)
             UNION ALL
             SELECT s.email, true, 0 FROM mail_senders s
             WHERE s.words @@ (SELECT words FROM looked_for)
         )
         SELECT f.email, bool_or(f.approved) AS approved, sum(f.messages)::bigint AS messages
         FROM found f WHERE f.email IS NOT NULL
         GROUP BY f.email ORDER BY f.email LIMIT {most}"
    )
    .select_as::<Naming>()
    .await
}

/// A message the database knows.
#[derive(db::FromRow)]
struct Known {
    company_id: Ulid,
    id: Ulid,
    state: String,
}

/// Look at every message that is there, on the worker: read the new ones,
/// take the files of those that were let in, and remove what is over. One
/// that fails keeps no other waiting.
///
/// # Errors
///
/// Returns the storage error when they cannot be listed.
pub async fn take(storage: &Storage, settings: &ScanMail) -> laravel::Result<()> {
    let Some(domain) = settings.domain() else {
        return Ok(());
    };
    let mut new = 0;
    for key in storage.arrived_mail().await? {
        let done = async {
            let known = db::query!("SELECT company_id, id, state FROM mail_read_already({key})")
                .select_as::<Known>()
                .await?;
            if known.is_empty() {
                if new == AT_ONCE {
                    return Ok(());
                }
                new += 1;
                return arrived(storage, settings, domain, &key).await;
            }
            let mut over = true;
            for one in &known {
                over &= go_on(storage, settings, domain, &key, one).await?;
            }
            if over {
                storage.drop_mail(&key).await?;
            }
            Ok(())
        };
        let done: laravel::Result<()> = done.await;
        if let Err(error) = done {
            laravel::report(error);
        }
    }
    Ok(())
}

/// The message kept as `key`; none when it is gone or is no message.
async fn read(
    storage: &Storage,
    settings: &ScanMail,
    domain: &str,
    key: &str,
) -> laravel::Result<Option<Message>> {
    let Some(raw) = storage.mail(key).await? else {
        return Ok(None);
    };
    let (domain, checked_by) = (domain.to_owned(), settings.checked_by.clone());
    let read = tokio::task::spawn_blocking(move || message::read(&raw, &domain, &checked_by));
    Ok(read.await?)
}

/// A message nobody looked at yet.
async fn arrived(
    storage: &Storage,
    settings: &ScanMail,
    domain: &str,
    key: &str,
) -> laravel::Result<()> {
    let mut companies: Vec<Ulid> = Vec::new();
    let message = read(storage, settings, domain, key).await?;
    for word in message.iter().flat_map(|message| &message.to) {
        let company = db::query!("SELECT company_of_mail_address({word})")
            .scalar::<Option<Ulid>>()
            .await?;
        if let Some(company) = company.flatten()
            && !companies.contains(&company)
        {
            companies.push(company);
        }
    }
    let Some(message) = message.filter(|_| !companies.is_empty()) else {
        tracing::warn!("Mail to no address that works was thrown away");
        return storage.drop_mail(key).await;
    };
    for company in companies {
        tenancy::within_for_worker(company, async |tx| note(tx, company, key, &message).await)
            .await?;
    }
    Ok(())
}

/// Write down a new message to `company`: held, or with its files on their
/// way.
async fn note(
    tx: &mut Transaction<'_>,
    company: Ulid,
    key: &str,
    message: &Message,
) -> laravel::Result<()> {
    let (id, from) = (str::ulid(), &message.from);
    let to = db::query!(tx, "SELECT mail_goes_to({from})")
        .scalar::<Option<i64>>()
        .await?
        .flatten();
    let approved: Option<bool> = db::query!(
        tx,
        "SELECT EXISTS (SELECT 1 FROM mail_senders s WHERE s.email = {from})"
    )
    .scalar()
    .await?;
    let (state, why, user) = match (message.files.len(), to) {
        (0, _) => ("nothing", Some("no_file"), None),
        (files, _) if files > MOST_FILES => ("nothing", Some("too_many"), None),
        (_, Some(user)) if message.proven => ("taken", None, Some(user)),
        _ if approved != Some(true) => ("held", Some("sender"), None),
        (_, None) => ("held", Some("person"), None),
        (_, Some(_)) => ("held", Some("unproven"), None),
    };
    let files = i32::try_from(message.files.len()).unwrap_or(i32::MAX);
    let proven = message.proven;
    let new = db::query!(
        tx,
        "INSERT INTO mail_messages (company_id, id, storage_key, from_email, proven, files, state, why, user_id)
         VALUES ({company}, {id}, {key}, {from}, {proven}, {files}, {state}, {why}, {user})
         ON CONFLICT (company_id, storage_key) DO NOTHING"
    )
    .update()
    .await?;
    if new == 0 {
        return Ok(());
    }
    if let Some(user) = user {
        bring(tx, company, id, user, message).await?;
    } else if state == "held" {
        activity::record(tx, company, None, &Event::MailWasHeld { mail: id }).await?;
    }
    Ok(())
}

/// What there is to do with a message that was read before. True once nothing
/// needs its file any more.
async fn go_on(
    storage: &Storage,
    settings: &ScanMail,
    domain: &str,
    key: &str,
    known: &Known,
) -> laravel::Result<bool> {
    let (company, id) = (known.company_id, known.id);
    match known.state.as_str() {
        "held" => Ok(false),
        "let_in" => {
            let Some(message) = read(storage, settings, domain, key).await? else {
                return Ok(false);
            };
            tenancy::within_for_worker(company, async |tx| {
                let user: Option<i64> = db::query!(
                    tx,
                    "SELECT m.user_id FROM mail_messages m WHERE m.id = {id} AND m.state = 'let_in' FOR UPDATE"
                )
                .scalar()
                .await?;
                let Some(user) = user else {
                    return Ok(());
                };
                db::query!(
                    tx,
                    "UPDATE mail_messages SET state = 'taken' WHERE id = {id}"
                )
                .update()
                .await?;
                bring(tx, company, id, user, &message).await
            })
            .await?;
            Ok(false)
        }
        "taken" => {
            // A file our staff may still let through is taken out of its
            // message again.
            let waits = tenancy::within_for_worker(company, async |tx| {
                db::query!(
                    tx,
                    "SELECT EXISTS (
                         SELECT 1 FROM uploads u
                         JOIN mail_files f ON f.company_id = u.company_id AND f.upload_id = u.id
                         WHERE f.message_id = {id}
                           AND (u.status IN ('quarantined', 'held')
                                OR u.status = 'rejected' AND u.virus IS NOT NULL AND u.cleared_at IS NULL))"
                )
                .scalar::<bool>()
                .await
            })
            .await?;
            Ok(waits == Some(false))
        }
        _ => Ok(true),
    }
}

/// Make an upload of each file of `message`, in the Inbox of `user`, and send
/// it for its checks.
async fn bring(
    tx: &mut Transaction<'_>,
    company: Ulid,
    mail: Ulid,
    user: i64,
    message: &Message,
) -> laravel::Result<()> {
    let folder = Folder::of(tx, company).await?;
    let capture = Capture::by_email(mail);
    for (number, file) in (0_i32..).zip(&message.files) {
        let (upload, key) = (str::ulid(), folder.new_upload());
        let size = i64::try_from(file.size).unwrap_or(i64::MAX);
        db::query!(
            tx,
            "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id,
                                  status, channel, sent_from, created_at)
             VALUES ({company}, {upload}, {user}, {file.name}, {file.media_type}, {size}, {key}, '',
                     'quarantined', {capture.channel}, {capture.sent_from}, now() + {number} * interval '1 microsecond')"
        )
        .insert()
        .await?;
        db::query!(
            tx,
            "INSERT INTO mail_files (company_id, upload_id, message_id, number) VALUES ({company}, {upload}, {mail}, {number})"
        )
        .insert()
        .await?;
        // Sent once this is committed.
        ScanUpload {
            company_id: company,
            upload_id: upload,
        }
        .dispatch()
        .await?;
    }
    Ok(())
}

/// Which file of which message an upload is.
#[derive(db::FromRow)]
pub(crate) struct Taking {
    storage_key: String,
    number: i32,
}

/// The message `upload` came in; none when it came another way.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn taking(
    tx: &mut Transaction<'_>,
    upload: Ulid,
) -> laravel::Result<Option<Taking>> {
    db::query!(
        tx,
        "SELECT m.storage_key, f.number FROM mail_files f
         JOIN mail_messages m ON m.company_id = f.company_id AND m.id = f.message_id
         WHERE f.upload_id = {upload}"
    )
    .select_one_as::<Taking>()
    .await
}

/// The file itself, of `size` bytes; none when its message is gone.
///
/// # Errors
///
/// Returns the storage error.
pub(crate) async fn content(
    storage: &Storage,
    taking: &Taking,
    size: i64,
) -> laravel::Result<Option<Vec<u8>>> {
    let Some(raw) = storage.mail(&taking.storage_key).await? else {
        return Ok(None);
    };
    let number = usize::try_from(taking.number).unwrap_or(usize::MAX);
    let taken = tokio::task::spawn_blocking(move || message::file(&raw, number)).await?;
    Ok(taken.filter(|file| i64::try_from(file.len()) == Ok(size)))
}
