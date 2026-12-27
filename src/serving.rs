//! Giving a person's file to someone (W3.6, D-192). The app gives each one
//! itself, and here alone: every request looks at what the person may open at
//! that moment, and writes its Activity log entry before the first byte goes
//! out ("no log, no access", D-060). So an address is worth nothing to anyone
//! else, or to someone who lost access.
//!
//! Someone with View knows only of the Official Version (D-158): any other is
//! a 404 for them, as is one in Trash, another company's or none at all.

use bytes::Bytes;
use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::stream::Stream;

use crate::access::{self, Gate, Level};
use crate::activity::{self, Access, Origin};
use crate::storage::Storage;
use crate::versions::State;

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

/// What is stored of a Version the person may open.
#[derive(db::FromRow)]
struct Found {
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
        "SELECT s.state, o.storage_key, o.filename, o.media_type, o.size_bytes,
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

/// The Original file of `version`, a Document and a number, for `user`, who holds the `download`
/// ability: the handler has checked it.
///
/// # Errors
///
/// 404 when the person cannot open the Document or may not know of this
/// Version; a 503 when the file is not what was stored (D-196), the log
/// entry cannot be written or storage does not give the file. Nothing of the file is given with any of them.
pub async fn original(
    storage: &Storage,
    company: Ulid,
    user: i64,
    version: (Ulid, i32),
    origin: &Origin,
) -> laravel::Result<Given<impl Stream<Item = laravel::Result<Bytes>> + Send + use<>>> {
    let found = access::within(company, user, async |tx, gate| {
        found(tx, gate, version).await
    })
    .await?;
    if !found.sound {
        laravel::abort!(503, NOT_AS_STORED);
    }
    // Opened first, so that a file storage cannot give leaves no entry that
    // says it was downloaded.
    let opened = match storage.open_original(&found.storage_key).await {
        Ok(opened) => opened,
        Err(error) => {
            laravel::report(error);
            laravel::abort!(503, NOT_NOW);
        }
    };
    let logged = activity::record_access(
        company,
        user,
        Access::Downloaded,
        version.0,
        version.1,
        origin,
    )
    .await?;
    Ok(Given {
        name: found.filename,
        media_type: found.media_type,
        size: found.size_bytes,
        content: opened.give(logged),
    })
}
