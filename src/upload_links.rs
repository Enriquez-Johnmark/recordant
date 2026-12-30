//! Guest upload links (W12.3, D-254): someone without an account sends files
//! to whoever made the link, once.
//!
//! - **A link works in the name of whoever made it,** and what arrives waits
//!   in their Inbox. The database's `upload_link_state` says whether it works,
//!   for the list and for whoever opens one alike: the company's setting,
//!   their place in the company and the time. Nothing else here decides it.
//! - **Once:** the first file takes the link for the browser it came from,
//!   which goes on until it is done, a day has passed or the link runs out.
//!   In every other browser it is a link that never was.
//! - **Nothing comes back.** Its page says whose company it is, who asks and
//!   for what, and how much it takes; not what became of a file.
//! - **The link is shown once,** and the database keeps its hash. Whom it is
//!   for stays with it as long as something they sent is here, as the record
//!   of who did ([`forget`]).

use std::collections::HashMap;

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::time::Timestamp;
use laravel::validation::{InvalidInput, invalid};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::abilities::{self, Ability};
use crate::activity::{self, Event};
use crate::reentry::Reentered;
use crate::{forms, mfa, tenancy};

/// How many of one person may work at once.
pub const MOST: i64 = 20;
/// How many days one can last, how many files it takes and how many megabytes
/// each, as the form offers them; the second is the usual one.
pub const DAYS: [i64; 4] = [1, 7, 14, 30];
pub const FILES: [i32; 4] = [1, 5, 10, 20];
pub const MEGABYTES: [i64; 3] = [10, 50, 200];

const FOR_NEEDED: &str = "Say who it is for.";
const WHAT_NEEDED: &str = "Say what they should send.";
const DAYS_UNKNOWN: &str = "Choose how long the link works.";
const FILES_UNKNOWN: &str = "Choose how many files it takes.";
const SIZE_UNKNOWN: &str = "Choose how large a file can be.";
/// For someone in a company that does not have them.
pub const OFF: &str = "Your company doesn’t use upload links.";
pub const TOO_MANY: &str = "You can have at most 20 links that work. End one first.";
/// For whoever sends through one.
pub const FULL: &str = "This link takes no more files.";

/// A token's stored form, and that of the number made up for a browser. Each
/// is 40 random letters and digits, so no slow hash is needed.
fn hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// The address of a link.
fn address(token: &str) -> String {
    format!("{}/send/{token}", laravel::config().app.url)
}

/// A new link as typed.
#[laravel::input]
#[validate(authenticated)]
pub struct Typed {
    #[serde(default)]
    #[validate(max_length(300))]
    for_whom: Option<String>,
    #[serde(default)]
    #[validate(max_length(600))]
    needed: Option<String>,
    #[serde(default)]
    days: Option<i64>,
    #[serde(default)]
    files: Option<i32>,
    #[serde(default)]
    megabytes: Option<i64>,
}

/// Make a link for someone outside, in the name of `user`, and give its
/// address: this is the one time it is there to be read.
///
/// # Errors
///
/// 403 when the company has no such links, a form error for what does not fit
/// or past [`MOST`], or the database's error.
pub async fn make(company: Ulid, user: i64, typed: &Typed) -> laravel::Result<String> {
    let mut errors = InvalidInput::new();
    let mut line = |field: &'static str, typed: &Option<String>, most, needed: &'static str| {
        let mut wrong = false;
        let line = forms::line(
            field,
            typed.as_deref(),
            most,
            &mut |field: &str, message: &str| {
                wrong = true;
                errors.add(field, message);
            },
        );
        if line.is_none() && !wrong {
            errors.add(field, needed);
        }
        line
    };
    let for_whom = line("for_whom", &typed.for_whom, 100, FOR_NEEDED);
    let needed = line("needed", &typed.needed, 200, WHAT_NEEDED);
    let days = typed.days.filter(|days| DAYS.contains(days));
    if days.is_none() {
        errors.add("days", DAYS_UNKNOWN);
    }
    let files = typed.files.filter(|files| FILES.contains(files));
    if files.is_none() {
        errors.add("files", FILES_UNKNOWN);
    }
    let megabytes = typed.megabytes.filter(|size| MEGABYTES.contains(size));
    if megabytes.is_none() {
        errors.add("megabytes", SIZE_UNKNOWN);
    }
    let (Some(for_whom), Some(needed), Some(days), Some(files), Some(megabytes)) =
        (for_whom, needed, days, files, megabytes)
    else {
        return Err(errors.into());
    };
    let token = str::random(40);
    let (id, token_hash) = (str::ulid(), hash(&token));
    let from = i64::try_from(mfa::now())?;
    let until = from + days * 24 * 60 * 60;
    let bytes = megabytes * 1024 * 1024;
    tenancy::within(company, async |tx| {
        if !on(tx, company).await? {
            laravel::abort!(403, OFF);
        }
        // One at a time for a person, so that `MOST` holds.
        db::query!(
            tx,
            "SELECT 1 FROM memberships WHERE user_id = {user} AND deactivated_at IS NULL FOR NO KEY UPDATE"
        )
        .select()
        .await?;
        let there: Option<i64> = db::query!(
            tx,
            "SELECT count(*) FROM upload_links k
             WHERE k.user_id = {user} AND k.ended_at IS NULL AND k.expires_at > now()"
        )
        .scalar()
        .await?;
        if there.unwrap_or_default() >= MOST {
            invalid!(for_whom => TOO_MANY);
        }
        db::query!(
            tx,
            "INSERT INTO upload_links (company_id, id, user_id, for_whom, needed, token_hash, most_files, most_bytes,
                                       created_at, expires_at)
             VALUES ({company}, {id}, {user}, {for_whom}, {needed}, {token_hash}, {files}, {bytes},
                     to_timestamp({from}), to_timestamp({until}))"
        )
        .insert()
        .await?;
        let event = Event::UploadLinkMade {
            link: id,
            needed: &needed,
            days,
            files,
            megabytes,
        };
        activity::record(tx, company, Some(user), &event).await
    })
    .await?;
    Ok(address(&token))
}

/// Whether the people of `company` may make them.
async fn on(tx: &mut Transaction<'_>, company: Ulid) -> laravel::Result<bool> {
    let on = db::query!(
        tx,
        "SELECT upload_links FROM companies WHERE id = {company}"
    )
    .scalar::<bool>()
    .await?;
    Ok(on == Some(true))
}

/// A link in the list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Listed {
    pub id: Ulid,
    pub for_whom: Option<String>,
    /// None once it ended.
    pub needed: Option<String>,
    /// Who made it, in whose Inbox the files are.
    pub by: Option<String>,
    /// `works`, `expired`, `ended`, or `stopped` while whoever made it, or the
    /// company, may not have one.
    pub state: String,
    /// Whether someone has begun to send.
    pub taken: bool,
    pub most_files: i32,
    pub megabytes: i64,
    pub expires_at: String,
    /// How many files arrived.
    pub files: i64,
}

/// The page of the links.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Page {
    pub links: Vec<Listed>,
    /// Whether they may make one.
    pub may: bool,
    pub days: [i64; 4],
    pub files: [i32; 4],
    pub megabytes: [i64; 3],
}

/// The links `user` made, or everyone's for an admin: those that work first,
/// and what ended in the last 30 days.
///
/// # Errors
///
/// Returns the database's error.
pub async fn list(company: Ulid, user: i64, all: bool) -> laravel::Result<Page> {
    tenancy::within(company, async |tx| {
        let links = db::query!(
            tx,
            // How it stands with one, and what came through it, only of those
            // that are shown: a company may have thousands. One that was
            // ended cannot work.
            "WITH k AS MATERIALIZED (
                 SELECT k.*, k.ended_at IS NULL AND upload_link_state(k.id) = 'works' AS works FROM upload_links k
                 WHERE ({all} OR k.user_id = {user})
                   AND coalesce(k.ended_at, k.expires_at) > now() - interval '30 days'
                 ORDER BY works DESC, k.created_at DESC, k.id DESC
                 LIMIT 200
             )
             SELECT k.id, k.for_whom, k.needed, u.name AS by, s.state, k.taken_at IS NOT NULL AS taken, k.most_files,
                    k.most_bytes / 1048576 AS megabytes,
                    to_char(k.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS expires_at, a.files
             FROM k
             LEFT JOIN users u ON u.id = k.user_id
             CROSS JOIN LATERAL (SELECT upload_link_state(k.id) AS state) s
             CROSS JOIN LATERAL (
                 SELECT count(*) AS files FROM uploads l
                 WHERE l.company_id = k.company_id AND l.channel = 'link' AND l.sent_from = k.id AND l.status <> 'uploading'
                   AND NOT EXISTS (SELECT 1 FROM scan_parts p WHERE p.company_id = l.company_id AND p.upload_id = l.id)) a
             ORDER BY k.works DESC, k.created_at DESC, k.id DESC"
        )
        .select_as::<Listed>()
        .await?;
        Ok(Page {
            links,
            may: on(tx, company).await?,
            days: DAYS,
            files: FILES,
            megabytes: MEGABYTES,
        })
    })
    .await
}

/// Whether the Inbox of `user` leads to the page: they may make one, or made
/// one.
///
/// # Errors
///
/// Returns the database's error.
pub async fn has_page(tx: &mut Transaction<'_>, company: Ulid, user: i64) -> laravel::Result<bool> {
    if on(tx, company).await? {
        return Ok(true);
    }
    let there = db::query!(
        tx,
        "SELECT EXISTS (SELECT 1 FROM upload_links k WHERE k.user_id = {user} AND k.ended_at IS NULL)"
    )
    .scalar::<bool>()
    .await?;
    Ok(there == Some(true))
}

/// End link `id` for good: `user`'s own, or any for an admin.
///
/// # Errors
///
/// 404 for one they may not know of or that ended already, or the database's
/// error.
pub async fn end(company: Ulid, user: i64, all: bool, id: Ulid) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        let ended = db::query!(
            tx,
            "UPDATE upload_links SET ended_at = now(), ended_by = {user}, needed = NULL
             WHERE id = {id} AND ended_at IS NULL AND ({all} OR user_id = {user})"
        )
        .update()
        .await?;
        if ended == 0 {
            laravel::abort!(404);
        }
        let event = Event::UploadLinkEnded { link: id };
        activity::record(tx, company, Some(user), &event).await
    })
    .await
}

/// End every link of `company` made before `backup`, after its database was
/// restored from it: one that was used since would work again. Gives how
/// many. Those made afterwards stay, so that it can be done twice.
///
/// # Errors
///
/// Returns the database's error.
pub async fn end_all(company: Ulid, backup: Timestamp) -> laravel::Result<u64> {
    tenancy::within(company, async |tx| {
        let ended = db::query!(
            tx,
            "UPDATE upload_links SET ended_at = now(), needed = NULL
             WHERE ended_at IS NULL AND created_at <= {backup}"
        )
        .update()
        .await?;
        if ended > 0 {
            let event = Event::UploadLinksEnded { links: ended };
            activity::record(tx, company, None, &event).await?;
        }
        Ok(ended)
    })
    .await
}

/// End those that ran out, and take the name from each that ended 30 days ago
/// and through which nothing came that is still here: until then it says who
/// sent it. Gives how many names went.
///
/// # Errors
///
/// Returns the database's error.
pub async fn forget(company: Ulid) -> laravel::Result<u64> {
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "UPDATE upload_links SET ended_at = now(), needed = NULL
             WHERE ended_at IS NULL AND (expires_at <= now() OR taken_at <= now() - interval '1 day')"
        )
        .update()
        .await?;
        db::query!(
            tx,
            "UPDATE upload_links k SET for_whom = NULL
             WHERE k.ended_at <= now() - interval '30 days' AND k.for_whom IS NOT NULL
               AND NOT EXISTS (SELECT 1 FROM uploads u
                               WHERE u.company_id = k.company_id AND u.channel = 'link' AND u.sent_from = k.id
                                 AND u.status IN ('uploading', 'quarantined', 'held'))
               AND NOT EXISTS (SELECT 1 FROM versions v
                               WHERE v.company_id = k.company_id AND v.channel = 'link' AND v.sent_from = k.id)"
        )
        .update()
        .await
    })
    .await
}

/// Say whether the people of `company` may make them. Without, every link
/// stops at once; they work again when it is set back.
///
/// # Errors
///
/// 403 when `actor` is not a company admin, or the database's error.
pub async fn set(
    _reentered: &Reentered,
    company: Ulid,
    actor: i64,
    on: bool,
) -> laravel::Result<()> {
    abilities::within_requiring(company, actor, Ability::Admin, async |tx| {
        let changed = db::query!(
            tx,
            "UPDATE companies SET upload_links = {on}, updated_at = now() WHERE id = {company} AND upload_links <> {on}"
        )
        .update()
        .await?;
        if changed == 0 {
            return Ok(());
        }
        let event = Event::UploadLinksChanged { on };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// A link that works, as someone outside opened it in a browser that may use
/// it. Only [`open`] makes one.
#[derive(Clone, Debug)]
pub struct Opened {
    pub company: Ulid,
    pub id: Ulid,
    /// Whoever made it, in whose name the files arrive.
    pub maker: i64,
    pub most_bytes: i64,
    /// This browser took it.
    pub taken: bool,
}

#[derive(db::FromRow)]
struct Row {
    user_id: i64,
    most_bytes: i64,
    taken_by: Option<String>,
}

/// The link of `token` for the browser whose number is `browser`; none when it
/// does not work or another browser took it, for every reason alike.
///
/// # Errors
///
/// Returns the database's error.
pub async fn open(token: &str, browser: Option<&str>) -> laravel::Result<Option<Opened>> {
    let hashed = hash(token);
    let found: Option<(Ulid, Ulid)> =
        db::query!("SELECT company_id, id FROM upload_link_of_token({hashed})")
            .select_one_as()
            .await?;
    let Some((company, id)) = found else {
        return Ok(None);
    };
    let row = tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "SELECT k.user_id, k.most_bytes, k.taken_by FROM upload_links k
             WHERE k.id = {id} AND upload_link_state(k.id) = 'works'"
        )
        .select_one_as::<Row>()
        .await
    })
    .await?;
    let Some(row) = row else { return Ok(None) };
    let taken = row.taken_by.is_some();
    if taken && row.taken_by != browser.map(hash) {
        return Ok(None);
    }
    Ok(Some(Opened {
        company,
        id,
        maker: row.user_id,
        most_bytes: row.most_bytes,
        taken,
    }))
}

/// What the page of a link says, and nothing more.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shown {
    pub company: String,
    pub by: String,
    pub needed: String,
    /// How many files it still takes.
    pub left: i64,
    pub megabytes: i64,
    pub until: String,
    pub sent: Vec<Sent>,
}

/// A file they sent, as they named it. Their browser knows its id already.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, db::FromRow)]
pub struct Sent {
    pub id: Ulid,
    pub name: String,
}

#[derive(db::FromRow)]
struct About {
    company: String,
    by: String,
    needed: String,
    most_files: i64,
    megabytes: i64,
    until: String,
    /// How many files were begun or sent.
    begun: i64,
}

impl Opened {
    /// What its page says to this browser.
    ///
    /// # Errors
    ///
    /// Returns the database's error.
    pub async fn shown(&self) -> laravel::Result<Option<Shown>> {
        let link = self.id;
        tenancy::within(self.company, async |tx| {
            let about = db::query!(
                tx,
                "SELECT c.name AS company, u.name AS by, k.needed, k.most_files::bigint AS most_files,
                        k.most_bytes / 1048576 AS megabytes,
                        to_char(least(k.expires_at, k.taken_at + interval '1 day') AT TIME ZONE 'UTC',
                                'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS until,
                        (SELECT count(*) FROM uploads l
                         WHERE l.company_id = k.company_id AND l.channel = 'link' AND l.sent_from = k.id
                           AND NOT EXISTS (SELECT 1 FROM scan_parts p
                                           WHERE p.company_id = l.company_id AND p.upload_id = l.id)) AS begun
                 FROM upload_links k
                 JOIN companies c ON c.id = k.company_id
                 JOIN users u ON u.id = k.user_id
                 WHERE k.id = {link} AND k.needed IS NOT NULL"
            )
            .select_one_as::<About>()
            .await?;
            let Some(about) = about else { return Ok(None) };
            let sent = db::query!(
                tx,
                "SELECT l.id, l.filename AS name FROM uploads l
                 WHERE l.channel = 'link' AND l.sent_from = {link} AND l.status <> 'uploading'
                   AND NOT EXISTS (SELECT 1 FROM scan_parts p WHERE p.company_id = l.company_id AND p.upload_id = l.id)
                 ORDER BY l.created_at, l.id"
            )
            .select_as::<Sent>()
            .await?;
            Ok(Some(Shown {
                company: about.company,
                by: about.by,
                needed: about.needed,
                left: (about.most_files - about.begun).max(0),
                megabytes: about.megabytes,
                until: about.until,
                sent,
            }))
        })
        .await
    }

    /// Take it for the browser whose number is `browser`, if nobody has, in
    /// the transaction that begins a file; and make sure that it takes one
    /// more.
    ///
    /// # Errors
    ///
    /// 404 when it works no more or another browser was first, a form error
    /// when it is full, or the database's error.
    pub(crate) async fn take(
        &self,
        tx: &mut Transaction<'_>,
        browser: &str,
    ) -> laravel::Result<()> {
        let (link, browser) = (self.id, hash(browser));
        // Held first, so that two files at once are counted one after the
        // other, and one that ends meanwhile is seen to have ended.
        db::query!(
            tx,
            "SELECT 1 FROM upload_links WHERE id = {link} FOR UPDATE"
        )
        .select()
        .await?;
        let row = db::query!(
            tx,
            "SELECT k.most_files::bigint, k.taken_by FROM upload_links k
             WHERE k.id = {link} AND upload_link_state(k.id) = 'works'"
        )
        .select_one_as::<(i64, Option<String>)>()
        .await?;
        let Some((most, taken_by)) = row else {
            laravel::abort!(404)
        };
        match taken_by {
            None => {
                db::query!(
                    tx,
                    "UPDATE upload_links SET taken_at = now(), taken_by = {browser} WHERE id = {link}"
                )
                .update()
                .await?;
                let event = Event::UploadLinkUsed { link };
                activity::record(tx, self.company, None, &event).await?;
            }
            Some(taken_by) if taken_by == browser => {}
            Some(_) => laravel::abort!(404),
        }
        let begun: Option<i64> = db::query!(
            tx,
            "SELECT count(*) FROM uploads l
             WHERE l.channel = 'link' AND l.sent_from = {link}
               AND NOT EXISTS (SELECT 1 FROM scan_parts p WHERE p.company_id = l.company_id AND p.upload_id = l.id)"
        )
        .scalar()
        .await?;
        if begun.unwrap_or_default() >= most {
            invalid!(size => FULL);
        }
        Ok(())
    }

    /// Whoever sends is done: the link ends.
    ///
    /// # Errors
    ///
    /// Returns the database's error.
    pub async fn finish(&self) -> laravel::Result<()> {
        let link = self.id;
        tenancy::within(self.company, async |tx| {
            let ended = db::query!(
                tx,
                "UPDATE upload_links SET ended_at = now(), needed = NULL WHERE id = {link} AND ended_at IS NULL"
            )
            .update()
            .await?;
            if ended == 0 {
                return Ok(());
            }
            activity::record(tx, self.company, None, &Event::UploadLinkEnded { link }).await
        })
        .await
    }
}

/// Whom each link of the company is or was for, for the Activity log's words.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn names(tx: &mut Transaction<'_>) -> laravel::Result<Vec<(Ulid, String)>> {
    db::query!(
        tx,
        "SELECT id, for_whom FROM upload_links WHERE for_whom IS NOT NULL ORDER BY id"
    )
    .select_as::<(Ulid, String)>()
    .await
}

/// The same, of those through which a Version of `document` came.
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
        "SELECT DISTINCT k.id, k.for_whom FROM versions v
         JOIN upload_links k ON k.company_id = v.company_id AND k.id = v.sent_from
         WHERE v.document_id = {document} AND v.channel = 'link' AND k.for_whom IS NOT NULL"
    )
    .select_as::<(Ulid, String)>()
    .await?
    .into_iter()
    .collect())
}

/// A link whose words name someone (W11.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Naming {
    pub id: Ulid,
    pub for_whom: Option<String>,
    pub needed: Option<String>,
}

/// The links with a name by `naming` in whom they are for or what they ask.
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
        "SELECT k.id, k.for_whom, k.needed FROM upload_links k
         WHERE EXISTS (SELECT 1 FROM jsonb_array_elements_text({naming}::jsonb) AS n (word)
                       WHERE k.words @@ n.word::tsquery)
         ORDER BY k.created_at, k.id
         LIMIT {most}"
    )
    .select_as::<Naming>()
    .await
}
