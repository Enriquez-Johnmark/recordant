//! Giving a person's file, or a page of it, to someone (W3.6, D-192). The app
//! gives each one itself, and here alone: every request looks at what the person may open at
//! that moment, and writes its Activity log entry before the first byte goes
//! out ("no log, no access", D-060). So an address is worth nothing to anyone
//! else, or to someone who lost access.
//!
//! Someone with View knows only of the Official Version (D-158): any other is
//! a 404 for them, as is one in Trash, another company's or none at all.

use bytes::Bytes;
use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::stream::{Stream, TryStreamExt};

use crate::access::{self, Gate, Level};
use crate::activity::{self, Access, LinkUse, Logged, Origin};
use crate::previews;
use crate::searchable::{self, Copy};
use crate::sharing;
use crate::storage::Storage;
use crate::tenancy;
use crate::unlocking;
use crate::versions::State;
use crate::viruses::{self, INFECTED};

/// What someone is told when storage does not give a file.
pub const NOT_NOW: &str = "This file can't be opened right now. Try again in a few minutes.";

/// What someone is told of a file that is no longer what was stored (W5.3).
pub const NOT_AS_STORED: &str = "This file is no longer exactly what was stored, so it can't be given out. We are looking into it.";

/// A file on its way to someone who may have it.
pub struct Given<S> {
    pub name: String,
    pub media_type: String,
    pub size: i64,
    pub content: S,
}

/// What is shown of a page, for someone who may see it.
pub struct Page {
    pub media_type: String,
    pub content: Vec<u8>,
}

/// What is stored of a Version the person may open.
#[derive(db::FromRow)]
struct Found {
    id: Ulid,
    state: String,
    storage_key: String,
    filename: String,
    media_type: String,
    size_bytes: i64,
    sound: bool,
}

/// Version `number` of a Document in a Folder the person can open, if they
/// may know of it.
async fn found(
    tx: &mut Transaction<'_>,
    gate: &mut Gate,
    (document, number): (Ulid, i32),
) -> laravel::Result<Found> {
    let folder = gate.document(tx, document, Level::View).await?;
    let level = gate.folder(tx, folder, Level::View).await?;
    let found = db::query!(
        tx,
        "SELECT v.id, s.state, o.storage_key, o.filename, o.media_type, o.size_bytes,
                file_is_sound(v.company_id, v.id) AS sound
         FROM versions v
         JOIN version_states s ON s.company_id = v.company_id AND s.version_id = v.id
         JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
         WHERE v.document_id = {document} AND v.number = {number} AND s.trashed_at IS NULL"
    )
    .select_one_as::<Found>()
    .await?;
    match found {
        Some(found) if level >= Level::Contribute || found.state == State::Official.name() => {
            Ok(found)
        }
        _ => laravel::abort!(404),
    }
}

/// The key of `version`, a Document and a number, that the person can open.
///
/// # Errors
///
/// 404 when they cannot or may not know of it, or the database's error.
pub(crate) async fn may_open(
    tx: &mut Transaction<'_>,
    gate: &mut Gate,
    version: (Ulid, i32),
) -> laravel::Result<Ulid> {
    Ok(found(tx, gate, version).await?.id)
}

#[derive(db::FromRow)]
struct Copied {
    storage_key: String,
    media_type: String,
    size_bytes: i64,
}

/// The searchable copy of `version` (W9.5, D-213), as [`original`] gives the
/// file itself.
///
/// # Errors
///
/// As [`original`], and 404 when there is no copy that is up to date.
pub async fn searchable_copy(
    storage: &Storage,
    company: Ulid,
    user: i64,
    version: (Ulid, i32),
    origin: &Origin,
) -> laravel::Result<Given<impl Stream<Item = laravel::Result<Bytes>> + Send + use<>>> {
    let (found, copy) = access::within(company, user, async |tx, gate| {
        let found = found(tx, gate, version).await?;
        let id = found.id;
        let ready = searchable::of(tx, &[id]).await?.get(&id) == Some(&Copy::Ready);
        let copy = db::query!(
            tx,
            "SELECT storage_key, media_type, size_bytes FROM derived_files
             WHERE version_id = {id} AND kind = 'searchable' AND {ready}"
        )
        .select_one_as::<Copied>()
        .await?;
        match copy {
            Some(copy) => Ok((found, copy)),
            None => laravel::abort!(404),
        }
    })
    .await?;
    let name = searchable::name(&found.filename);
    let access = Access::CopyDownloaded;
    derived(
        storage,
        (company, user),
        version,
        (name, copy),
        access,
        origin,
    )
    .await
}

/// The copy of `version` that opens without its password (W14.7, D-219), as
/// [`original`] gives the file itself.
///
/// # Errors
///
/// As [`original`], and 404 when there is no such copy.
pub async fn unlocked_copy(
    storage: &Storage,
    company: Ulid,
    user: i64,
    version: (Ulid, i32),
    origin: &Origin,
) -> laravel::Result<Given<impl Stream<Item = laravel::Result<Bytes>> + Send + use<>>> {
    let (found, copy) = access::within(company, user, async |tx, gate| {
        let found = found(tx, gate, version).await?;
        let copy = db::query!(
            tx,
            "SELECT d.storage_key, d.media_type, d.size_bytes FROM derived_files d
             JOIN unlockings u ON u.company_id = d.company_id AND u.version_id = d.version_id
             WHERE d.version_id = {found.id} AND d.kind = 'unlocked' AND u.state = 'ready'"
        )
        .select_one_as::<Copied>()
        .await?;
        let Some(copy) = copy else {
            laravel::abort!(404);
        };
        if viruses::virus_in(tx, found.id).await?.is_some() {
            laravel::abort!(503, INFECTED);
        }
        Ok((found, copy))
    })
    .await?;
    let name = unlocking::name(&found.filename);
    let access = Access::UnlockedDownloaded;
    derived(
        storage,
        (company, user),
        version,
        (name, copy),
        access,
        origin,
    )
    .await
}

/// A file we made of `version`, which the person was found to be allowed.
async fn derived(
    storage: &Storage,
    (company, user): (Ulid, i64),
    version: (Ulid, i32),
    (name, copy): (String, Copied),
    access: Access,
    origin: &Origin,
) -> laravel::Result<Given<impl Stream<Item = laravel::Result<Bytes>> + Send + use<>>> {
    let opened = asked(storage.open_derived(&copy.storage_key)).await?;
    let logged =
        activity::record_access(company, user, access, version.0, version.1, origin).await?;
    Ok(Given {
        name,
        media_type: copy.media_type,
        size: copy.size_bytes,
        content: opened.give(logged),
    })
}

/// The Original file of `version`, a Document and a number, for `user`, who holds the `download`
/// ability: the handler has checked it.
///
/// # Errors
///
/// 404 when the person cannot open the Document or may not know of this
/// Version; a 503 when the file is not what was stored (D-196), a virus was
/// found in it (D-219, D-257), the log
/// entry cannot be written or storage does not give the file. Nothing of the file is given with any of them.
pub async fn original(
    storage: &Storage,
    company: Ulid,
    user: i64,
    version: (Ulid, i32),
    origin: &Origin,
) -> laravel::Result<Given<impl Stream<Item = laravel::Result<Bytes>> + Send + use<>>> {
    give(storage, company, &To::Person(user), version, origin).await
}

/// The Original file that share link `link` gives (W12.1, D-248), as
/// [`original`] gives it to its maker.
///
/// # Errors
///
/// As [`original`], and 404 when the link gives no file or works no more.
pub async fn shared(
    storage: &Storage,
    link: &sharing::Opened,
    origin: &Origin,
) -> laravel::Result<Given<impl Stream<Item = laravel::Result<Bytes>> + Send + use<>>> {
    if !link.may_download {
        laravel::abort!(404);
    }
    let to = To::Link(link, LinkUse::Downloaded);
    let version = (link.document, link.number);
    give(storage, link.company, &to, version, origin).await
}

/// Whom something is given to.
enum To<'a> {
    Person(i64),
    /// Whoever has a share link, in its maker's name.
    Link(&'a sharing::Opened, LinkUse),
}

impl To<'_> {
    const fn user(&self) -> i64 {
        match self {
            Self::Person(user) => *user,
            Self::Link(link, _) => link.maker,
        }
    }

    async fn check(&self, tx: &mut Transaction<'_>) -> laravel::Result<()> {
        match self {
            Self::Person(_) => Ok(()),
            Self::Link(link, _) => link.still_works(tx).await,
        }
    }

    async fn log(
        &self,
        company: Ulid,
        access: Access,
        (document, number): (Ulid, i32),
        origin: &Origin,
    ) -> laravel::Result<Logged> {
        match self {
            Self::Person(user) => {
                activity::record_access(company, *user, access, document, number, origin).await
            }
            Self::Link(link, what) => activity::record_link(link, *what, origin).await,
        }
    }
}

async fn give(
    storage: &Storage,
    company: Ulid,
    to: &To<'_>,
    version: (Ulid, i32),
    origin: &Origin,
) -> laravel::Result<Given<impl Stream<Item = laravel::Result<Bytes>> + Send + use<>>> {
    let (found, virus) = access::within(company, to.user(), async |tx, gate| {
        to.check(tx).await?;
        let found = found(tx, gate, version).await?;
        let virus = viruses::virus_in(tx, found.id).await?;
        Ok((found, virus))
    })
    .await?;
    if !found.sound {
        laravel::abort!(503, NOT_AS_STORED);
    }
    if virus.is_some() {
        laravel::abort!(503, INFECTED);
    }
    // Opened first, so that a file storage cannot give leaves no entry that
    // says it was downloaded.
    let opened = asked(storage.open_original(&found.storage_key)).await?;
    let logged = to.log(company, Access::Downloaded, version, origin).await?;
    Ok(Given {
        name: found.filename,
        media_type: found.media_type,
        size: found.size_bytes,
        content: opened.give(logged),
    })
}

/// What is shown of page `page` of `version`, for `user`, who holds the `use`
/// ability. The entry says that they opened the Version; the next pages they
/// turn to are part of it (D-060).
///
/// # Errors
///
/// As [`original`], and 404 for a page that is not there.
pub async fn page(
    storage: &Storage,
    company: Ulid,
    user: i64,
    version: (Ulid, i32),
    page: i32,
    origin: &Origin,
) -> laravel::Result<Page> {
    show(storage, company, &To::Person(user), version, page, origin).await
}

/// What is shown of page `page` of what share link `link` gives (W12.1,
/// D-248), as [`page`] shows it to its maker. `visitor` is the number made up
/// for the browser it goes to.
///
/// # Errors
///
/// As [`page`], and 404 when the link works no more.
pub async fn shared_page(
    storage: &Storage,
    link: &sharing::Opened,
    visitor: Ulid,
    page: i32,
    origin: &Origin,
) -> laravel::Result<Page> {
    let to = To::Link(link, LinkUse::Opened { visitor });
    let version = (link.document, link.number);
    show(storage, link.company, &to, version, page, origin).await
}

async fn show(
    storage: &Storage,
    company: Ulid,
    to: &To<'_>,
    version: (Ulid, i32),
    page: i32,
    origin: &Origin,
) -> laravel::Result<Page> {
    let found = access::within(company, to.user(), async |tx, gate| {
        to.check(tx).await?;
        let version = found(tx, gate, version).await?;
        let page = previews::page(tx, version.id, page).await?;
        Ok((version.sound, page))
    })
    .await?;
    drawn(storage, company, to, version, found, origin).await
}

/// The same for the Inbox item `item`, which waits there for `user`, or for
/// anyone when they are a `reviewer` (W3.7, D-092). It is in no Folder yet.
///
/// # Errors
///
/// As [`page`]; 404 for an item that is not in their Inbox.
pub async fn inbox_page(
    storage: &Storage,
    company: Ulid,
    (user, reviewer): (i64, bool),
    item: Ulid,
    page: i32,
    origin: &Origin,
) -> laravel::Result<Page> {
    let found = tenancy::within(company, async |tx| {
        if !access::waits_in_inbox(tx, item, user, reviewer).await? {
            laravel::abort!(404)
        }
        let version = db::query!(
            tx,
            "SELECT v.id, file_is_sound(v.company_id, v.id) AS sound FROM versions v
             WHERE v.document_id = {item} AND v.number = 1"
        )
        .select_one_as::<Waiting>()
        .await?;
        let Some(version) = version else {
            laravel::abort!(404)
        };
        let page = previews::page(tx, version.id, page).await?;
        Ok((version.sound, page))
    })
    .await?;
    let to = To::Person(user);
    drawn(storage, company, &to, (item, 1), found, origin).await
}

#[derive(db::FromRow)]
struct Waiting {
    id: Ulid,
    sound: bool,
}

/// A page of `version` that the person was found to be allowed, and whether
/// its file is still what was stored.
async fn drawn(
    storage: &Storage,
    company: Ulid,
    to: &To<'_>,
    version: (Ulid, i32),
    (sound, page): (bool, Option<previews::Page>),
    origin: &Origin,
) -> laravel::Result<Page> {
    let Some(page) = page else {
        laravel::abort!(404)
    };
    if !sound {
        laravel::abort!(503, NOT_AS_STORED);
    }
    let opened = asked(storage.open_derived(&page.storage_key)).await?;
    let logged = to.log(company, Access::Viewed, version, origin).await?;
    // Small enough to be held (`MOST_OF_A_PAGE`), so one that breaks off half
    // way is no answer at all, not half of one.
    let whole = opened
        .give(logged)
        .try_fold(Vec::new(), async |mut all, piece| {
            all.extend_from_slice(&piece);
            Ok(all)
        });
    Ok(Page {
        media_type: page.media_type,
        content: asked(whole).await?,
    })
}

/// What storage answers; where it does not, the person is told to try again.
async fn asked<T>(storage: impl Future<Output = laravel::Result<T>>) -> laravel::Result<T> {
    match storage.await {
        Ok(given) => Ok(given),
        Err(error) => {
            laravel::report(error);
            laravel::abort!(503, NOT_NOW);
        }
    }
}
