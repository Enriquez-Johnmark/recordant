//! Share links (W12.1, D-248): one Official Version of a Document, for
//! whoever has the link, without an account.
//!
//! - **A link works in the name of whoever made it.** Every opening asks
//!   whether they could still share it: the company's setting, their right to
//!   download and their level on the Folder. The database's
//!   `share_link_state` answers that, for the list on the Document's page and
//!   for whoever opens one alike. Nothing else here decides it.
//! - **It is for the Version that was shared** and never for what replaces
//!   it: one that is no longer Official is not given out any more.
//! - **The link is shown once.** The database keeps its hash, and the hash of
//!   its password.
//! - **Nothing goes out without its entry** in the Activity log, as for
//!   people inside ([`activity::record_link`], D-060): [`crate::serving`]
//!   gives the file and its pages.
//! - A link that ended, expired, stopped or never was is one and the same to
//!   whoever tries it.

use laravel::cache;
use laravel::db::{self, Transaction};
use laravel::hash::{self, Password, PasswordHash};
use laravel::prelude::*;
use laravel::str::{self, Ulid};
use laravel::time::{Timestamp, ToSpan};
use laravel::validation::{InvalidInput, invalid};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::access::{self, Level, ToShare};
use crate::activity::{self, Event};
use crate::previews::{self, Preview};
use crate::reentry::Reentered;
use crate::{abilities, forms, mfa, tenancy, viruses};

/// How many of one Document may work at once.
pub const MOST: i64 = 20;
/// How many days one can last, as the form offers them; the second is the
/// usual one.
pub const DAYS: [i64; 4] = [1, 7, 30, 90];
/// The shortest password one can have, in characters.
pub const SHORTEST: usize = 8;
/// How many wrong passwords close a link, and for how many minutes.
const TRIES: i64 = 10;
const CLOSED_MINUTES: i64 = 15;

const FOR_NEEDED: &str = "Say who it is for.";
const DAYS_UNKNOWN: &str = "Choose how long the link works.";
const TOO_SHORT: &str = "Use at least 8 characters, or leave it empty.";
pub const NOT_OFFICIAL: &str =
    "This Version is not the Official one any more. Look at the page again before you share.";
pub const NOT_CHECKED: &str = "This file could not be checked for viruses, so it can’t be shared.";
pub const NOTHING_TO_SEE: &str =
    "Nothing of this file can be shown, so a link has to let them download it.";
pub const TOO_MANY: &str = "A Document can have at most 20 links that work. End one first.";
/// For someone who may do it in general, and not with this Document.
pub const NOT_YOURS: &str = "You can’t share this Document outside the company.";
pub const WRONG_PASSWORD: &str = "That is not the password of this link.";
pub const CLOSED: &str = "Too many wrong passwords. Try again in 15 minutes.";

/// Who may share a company's Documents with people outside.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum By {
    Nobody,
    /// Whoever manages the Folder.
    Manage,
    /// Whoever can add to it too; out of a Confidential folder still only
    /// whoever manages it.
    Contribute,
}

impl By {
    pub const ALL: [Self; 3] = [Self::Nobody, Self::Manage, Self::Contribute];

    /// The stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Nobody => "nobody",
            Self::Manage => "manage",
            Self::Contribute => "contribute",
        }
    }

    /// As the Activity log says it.
    #[must_use]
    pub fn words(name: &str) -> &'static str {
        match name {
            "manage" => "Whoever manages the Folder",
            "contribute" => "Whoever can add to the Folder",
            _ => "Nobody",
        }
    }
}

/// A token's or key's stored form. It is 40 random letters and digits, so no
/// slow hash is needed.
fn hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// The address of a link.
fn address(token: &str) -> String {
    format!("{}/shared/{token}", laravel::config().app.url)
}

/// A new link as typed.
#[laravel::input]
#[validate(authenticated)]
pub struct Typed {
    /// The Version the page showed.
    version: i32,
    #[serde(default)]
    #[validate(max_length(300))]
    for_whom: Option<String>,
    #[serde(default)]
    days: Option<i64>,
    #[serde(default)]
    download: bool,
    #[serde(default)]
    password: Option<Password>,
}

/// Make a link to Version `typed.version` of `document` for someone outside,
/// and give its address: this is the one time it is there to be read. The
/// handler has checked that `user` may download.
///
/// # Errors
///
/// 404 when they cannot open the Document and 403 when they may not share
/// it; a form error for what does not fit, or past [`MOST`]; or the
/// database's error.
pub async fn make(
    _reentered: &Reentered,
    company: Ulid,
    user: i64,
    document: Ulid,
    typed: &Typed,
) -> laravel::Result<String> {
    let mut errors = InvalidInput::new();
    let for_whom = forms::line(
        "for_whom",
        typed.for_whom.as_deref(),
        100,
        &mut |field: &str, message: &str| {
            errors.add(field, message);
        },
    );
    if for_whom.is_none() && errors.is_empty() {
        errors.add("for_whom", FOR_NEEDED);
    }
    let days = typed.days.filter(|days| DAYS.contains(days));
    if days.is_none() {
        errors.add("days", DAYS_UNKNOWN);
    }
    let password = typed
        .password
        .as_ref()
        .filter(|password| !password.as_str().is_empty());
    if password.is_some_and(|password| password.as_str().chars().count() < SHORTEST) {
        errors.add("password", TOO_SHORT);
    }
    let (Some(for_whom), Some(days), true) = (for_whom, days, errors.is_empty()) else {
        return Err(errors.into());
    };
    let kept = match password {
        Some(password) => Some(hash::make(password).await?),
        None => None,
    };
    let token = str::random(40);
    let (id, token_hash) = (str::ulid(), hash(&token));
    let from = i64::try_from(mfa::now())?;
    let until = from + days * 24 * 60 * 60;
    let (number, download) = (typed.version, typed.download);
    access::within(company, user, async |tx, gate| {
        let folder = gate.document(tx, document, Level::Contribute).await?;
        // One at a time for a Document, so that `MOST` holds.
        access::lock_document(tx, document).await?;
        if !may_share(tx, user, document).await? {
            // Out of a Confidential folder it takes that whatever is set.
            if set_to(tx, company).await? != By::Nobody.name() {
                gate.folder(tx, folder, Level::Manage).await?;
            }
            laravel::abort!(403, NOT_YOURS);
        }
        let Some(ToShare { version, unchecked }) =
            access::to_share(tx, document, number).await?
        else {
            invalid!(version => NOT_OFFICIAL);
        };
        if unchecked {
            invalid!(version => NOT_CHECKED);
        }
        if viruses::virus_in(tx, version).await?.is_some() {
            invalid!(version => viruses::INFECTED);
        }
        if !download {
            let shown = previews::of(tx, &[version]).await?.remove(&version);
            if shown.is_some_and(|shown| shown.done && shown.ready == 0) {
                invalid!(download => NOTHING_TO_SEE);
            }
        }
        let there: Option<i64> = db::query!(
            tx,
            "SELECT count(*) FROM share_links k
             JOIN versions v ON v.company_id = k.company_id AND v.id = k.version_id
             WHERE v.document_id = {document} AND k.ended_at IS NULL AND k.expires_at > now()"
        )
        .scalar()
        .await?;
        if there.unwrap_or_default() >= MOST {
            invalid!(for_whom => TOO_MANY);
        }
        db::query!(
            tx,
            "INSERT INTO share_links (company_id, id, version_id, user_id, for_whom, token_hash, password_hash,
                                      may_download, created_at, expires_at)
             VALUES ({company}, {id}, {version}, {user}, {for_whom}, {token_hash}, {kept}, {download},
                     to_timestamp({from}), to_timestamp({until}))"
        )
        .insert()
        .await?;
        let event = Event::DocumentShared {
            document,
            number,
            for_whom: &for_whom,
            days,
            download,
            password: kept.is_some(),
        };
        activity::record(tx, company, Some(user), &event).await
    })
    .await?;
    Ok(address(&token))
}

async fn may_share(tx: &mut Transaction<'_>, user: i64, document: Ulid) -> laravel::Result<bool> {
    let may = db::query!(tx, "SELECT may_share_outside({user}, {document})")
        .scalar::<bool>()
        .await?;
    Ok(may == Some(true))
}

async fn set_to(tx: &mut Transaction<'_>, company: Ulid) -> laravel::Result<String> {
    let by = db::query!(tx, "SELECT share_links FROM companies WHERE id = {company}")
        .scalar::<String>()
        .await?;
    Ok(by.unwrap_or_else(|| By::Nobody.name().to_owned()))
}

/// A link on the page of its Document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Listed {
    pub id: Ulid,
    /// The Version it gives.
    pub number: i32,
    pub for_whom: String,
    /// Who made it, in whose name it works.
    pub by: Option<String>,
    /// `works`, `expired`, or `stopped` when its maker could not share this
    /// Version any more.
    pub state: String,
    pub download: bool,
    pub password: bool,
    pub expires_at: String,
    /// How often it was opened, and when last.
    pub opened: i64,
    pub opened_at: Option<String>,
}

/// The links of a Document, for someone who may know of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OnDocument {
    pub links: Vec<Listed>,
    /// They may make one.
    pub may: bool,
    pub days: [i64; 4],
}

/// The links of `document` that `user`, who holds `level` on its Folder, may
/// know of: every one for whoever manages it, else their own. None when they
/// see none and could not make one either.
///
/// # Errors
///
/// Returns the database's error.
pub async fn of_document(
    tx: &mut Transaction<'_>,
    user: i64,
    document: Ulid,
    level: Level,
) -> laravel::Result<Option<OnDocument>> {
    if level < Level::Contribute {
        return Ok(None);
    }
    let all = level >= Level::Manage;
    let links = db::query!(
        tx,
        "SELECT k.id, v.number, k.for_whom, u.name AS by, share_link_state(k.id) AS state,
                k.may_download AS download, k.password_hash IS NOT NULL AS password,
                to_char(k.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS expires_at,
                o.opened, to_char(o.opened_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS opened_at
         FROM share_links k
         JOIN versions v ON v.company_id = k.company_id AND v.id = k.version_id
         LEFT JOIN users u ON u.id = k.user_id
         CROSS JOIN LATERAL (SELECT count(*) AS opened, max(b.opened_at) AS opened_at FROM share_link_openings b
                             WHERE b.company_id = k.company_id AND b.link_id = k.id) o
         WHERE v.document_id = {document} AND k.ended_at IS NULL AND ({all} OR k.user_id = {user})
         ORDER BY k.created_at DESC, k.id DESC
         LIMIT 200"
    )
    .select_as::<Listed>()
    .await?;
    let may = may_share(tx, user, document).await?;
    Ok((may || !links.is_empty()).then_some(OnDocument {
        links,
        may,
        days: DAYS,
    }))
}

/// End link `id` of `document` for good: `user`'s own, or any for whoever
/// manages the Folder.
///
/// # Errors
///
/// 404 for one they may not know of or that ended already, or the database's
/// error.
pub async fn end(company: Ulid, user: i64, document: Ulid, id: Ulid) -> laravel::Result<()> {
    access::within(company, user, async |tx, gate| {
        let folder = gate.document(tx, document, Level::View).await?;
        let all = gate.folder(tx, folder, Level::View).await? >= Level::Manage;
        let link = db::query!(
            tx,
            "SELECT v.number, k.for_whom FROM share_links k
             JOIN versions v ON v.company_id = k.company_id AND v.id = k.version_id
             WHERE k.id = {id} AND v.document_id = {document} AND k.ended_at IS NULL
               AND ({all} OR k.user_id = {user})
             FOR UPDATE OF k"
        )
        .select_one_as::<(i32, String)>()
        .await?;
        let Some((number, for_whom)) = link else {
            laravel::abort!(404)
        };
        db::query!(
            tx,
            "UPDATE share_links SET ended_at = now(), ended_by = {user}, for_whom = NULL WHERE id = {id}"
        )
        .update()
        .await?;
        let event = Event::ShareLinkEnded {
            document,
            number,
            for_whom: &for_whom,
        };
        activity::record(tx, company, Some(user), &event).await
    })
    .await
}

/// End every link of `company` made before `backup`, after its database was
/// restored from it: one that was ended since would work again. Gives how
/// many. Those made afterwards stay, so that it can be done twice.
///
/// # Errors
///
/// Returns the database's error.
pub async fn end_all(company: Ulid, backup: Timestamp) -> laravel::Result<u64> {
    tenancy::within(company, async |tx| {
        let ended = db::query!(
            tx,
            "UPDATE share_links SET ended_at = now(), for_whom = NULL
             WHERE ended_at IS NULL AND created_at <= {backup}"
        )
        .update()
        .await?;
        if ended > 0 {
            let event = Event::ShareLinksEnded { links: ended };
            activity::record(tx, company, None, &event).await?;
        }
        Ok(ended)
    })
    .await
}

/// Say who may share the Documents of `company`. With nobody, every link
/// stops at once; they work again when it is set back.
///
/// # Errors
///
/// 403 when `actor` is not a company admin, or the database's error.
pub async fn set(_reentered: &Reentered, company: Ulid, actor: i64, by: By) -> laravel::Result<()> {
    abilities::within_requiring(company, actor, abilities::Ability::Admin, async |tx| {
        let old: Option<String> = db::query!(
            tx,
            "SELECT share_links FROM companies WHERE id = {company} FOR NO KEY UPDATE"
        )
        .scalar()
        .await?;
        let (old, new) = (old.unwrap_or_default(), by.name());
        if old == new {
            return Ok(());
        }
        db::query!(
            tx,
            "UPDATE companies SET share_links = {new}, updated_at = now() WHERE id = {company}"
        )
        .update()
        .await?;
        let event = Event::SharingChanged { old: &old, new };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}

/// A link that works, as someone outside opened it. Only [`open`] makes one.
#[derive(Clone, Debug)]
pub struct Opened {
    pub company: Ulid,
    pub id: Ulid,
    /// Whoever made it, in whose name it is looked at.
    pub maker: i64,
    pub document: Ulid,
    pub number: i32,
    pub for_whom: String,
    pub may_download: bool,
    password: Option<PasswordHash>,
    version: Ulid,
}

#[derive(db::FromRow)]
struct Row {
    user_id: i64,
    document_id: Ulid,
    number: i32,
    for_whom: String,
    may_download: bool,
    password_hash: Option<PasswordHash>,
    version_id: Ulid,
}

/// The link of `token`, if it works; none for every other reason alike.
///
/// # Errors
///
/// Returns the database's error.
pub async fn open(token: &str) -> laravel::Result<Option<Opened>> {
    let hash = hash(token);
    let found: Option<(Ulid, Ulid)> =
        db::query!("SELECT company_id, id FROM share_link_of_token({hash})")
            .select_one_as()
            .await?;
    let Some((company, id)) = found else {
        return Ok(None);
    };
    let row = tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "SELECT k.user_id, v.document_id, v.number, k.for_whom, k.may_download, k.password_hash, k.version_id
             FROM share_links k JOIN versions v ON v.company_id = k.company_id AND v.id = k.version_id
             WHERE k.id = {id} AND share_link_state(k.id) = 'works'"
        )
        .select_one_as::<Row>()
        .await
    })
    .await?;
    Ok(row.map(|row| Opened {
        company,
        id,
        maker: row.user_id,
        document: row.document_id,
        number: row.number,
        for_whom: row.for_whom,
        may_download: row.may_download,
        password: row.password_hash,
        version: row.version_id,
    }))
}

/// What the page of a link shows of what is shared.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Shown {
    pub company: String,
    pub by: String,
    pub title: String,
    pub name: String,
    pub size: i64,
    pub media_type: String,
    pub until: String,
    pub download: bool,
    pub preview: Option<Preview>,
}

impl Opened {
    #[must_use]
    pub const fn needs_password(&self) -> bool {
        self.password.is_some()
    }

    /// Whether `password` is the link's. Ten wrong ones within 15 minutes
    /// close it for 15 minutes, for everyone: whoever guesses may come from
    /// many places.
    ///
    /// # Errors
    ///
    /// A form error when it is not, or while the link is closed; or the
    /// cache's error.
    pub async fn try_password(&self, password: &Password) -> laravel::Result<()> {
        let Some(kept) = &self.password else {
            return Ok(());
        };
        let closed = format!("share-link-closed:{}", self.id);
        if cache::has(&closed).await? {
            invalid!(password => CLOSED);
        }
        if hash::check(password, kept).await {
            return Ok(());
        }
        let wrong = format!("share-link-wrong:{}", self.id);
        let tries = cache::increment_or_add(&wrong, 1, CLOSED_MINUTES.minutes()).await?;
        if tries >= TRIES {
            cache::put(&closed, true, CLOSED_MINUTES.minutes()).await?;
            cache::forget(&wrong).await?;
        }
        invalid!(password => WRONG_PASSWORD);
    }

    /// What its page shows. The opening is in the Activity log already.
    ///
    /// # Errors
    ///
    /// Returns the database's error.
    pub async fn shown(&self, _logged: activity::Logged) -> laravel::Result<Option<Shown>> {
        tenancy::within(self.company, async |tx| {
            let Some(about) = access::shared(tx, self.id).await? else {
                return Ok(None);
            };
            let preview = previews::of(tx, &[self.version])
                .await?
                .remove(&self.version);
            // Nobody is given a file with a virus (D-257).
            let infected = viruses::virus_in(tx, self.version).await?.is_some();
            Ok(Some(Shown {
                company: about.company,
                by: about.by,
                title: about.title,
                name: about.filename,
                size: about.size_bytes,
                media_type: about.media_type,
                until: about.until,
                download: self.may_download && !infected,
                preview,
            }))
        })
        .await
    }

    /// Whether it still works, in the transaction that gives something out.
    ///
    /// # Errors
    ///
    /// 404 when it does not, or the database's error.
    pub(crate) async fn still_works(&self, tx: &mut Transaction<'_>) -> laravel::Result<()> {
        let state = db::query!(tx, "SELECT share_link_state({self.id})")
            .scalar::<String>()
            .await?;
        if state.as_deref() != Some("works") {
            laravel::abort!(404);
        }
        Ok(())
    }
}

/// A link whose words name someone (W11.4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, db::FromRow)]
pub struct Naming {
    pub document: Ulid,
    pub title: String,
    pub for_whom: String,
}
