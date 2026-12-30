//! A searchable copy of a scan (W9.5, D-213): the same pages as pictures,
//! with the words that were read from them unseen on top, as PDF/A. Someone
//! who may download a Version asks for it, the worker makes it, and it is
//! kept as a Derived file until its Version goes.
//!
//! The Original file stays the record, and nothing of it changes. None is
//! made of a signed PDF, or of one nobody could check for a signature
//! (D-159): a copy without the signature would pass for it, and the database
//! refuses it too.

use std::collections::HashMap;

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::access;
use crate::jobs::MakeSearchable;
use crate::pdfa::PdfA;
use crate::reading::{self, How};
use crate::storage::{Folder, Storage};
use crate::tools::{Ending, Tools};
use crate::{serving, tenancy};

/// The most pages a copy has; a longer file is offered none.
pub const MOST_PAGES: i32 = 500;

/// How many pages are made in one container.
const AT_A_TIME: u32 = 10;

pub(crate) const MEDIA_TYPE: &str = "application/pdf";

/// What someone is told when there is nothing to make one of.
pub const NOT_FOR_THIS: &str = "A searchable copy can't be made of this file.";

/// How it stands with the copy of a Version that can have one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Copy {
    /// Nobody asked for one, or its text was read again since.
    None,
    Making,
    Ready,
    Failed,
}

#[derive(db::FromRow)]
struct Row {
    version_id: Ulid,
    state: Option<String>,
    text_of: Option<i64>,
}

/// How it stands with the copies of `versions`, of those that can have one:
/// a scan or a photo with words on it that were read with their places. Ask
/// only for ones the person can see.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn of(
    tx: &mut Transaction<'_>,
    versions: &[Ulid],
) -> laravel::Result<HashMap<Ulid, Copy>> {
    let mut read: HashMap<Ulid, i64> = reading::placed(tx, versions)
        .await?
        .into_iter()
        .filter(|one| one.pages <= MOST_PAGES)
        .map(|one| (one.version_id, one.read_at))
        .collect();
    if read.is_empty() {
        return Ok(HashMap::new());
    }
    let asked = json!(read.keys().collect::<Vec<_>>());
    let rows = db::query!(
        tx,
        "SELECT o.version_id, c.state, (extract(epoch FROM c.text_of) * 1000000)::bigint AS text_of
         FROM original_files o
         LEFT JOIN searchable_copies c ON c.company_id = o.company_id AND c.version_id = o.version_id
         WHERE o.version_id = ANY (ARRAY(SELECT jsonb_array_elements_text({asked}::jsonb)))
           AND o.unchecked IS NULL AND file_is_sound(o.company_id, o.version_id)
           AND virus_in_file(o.company_id, o.version_id) IS NULL
           AND (o.digitally_signed = false OR o.media_type LIKE 'image/%')"
    )
    .select_as::<Row>()
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let read_at = read.remove(&row.version_id)?;
            let copy = match row.state.as_deref() {
                Some("waiting") => Copy::Making,
                Some("failed") => Copy::Failed,
                // One from before the text was read again is out of date.
                Some("ready") if row.text_of == Some(read_at) => Copy::Ready,
                _ => Copy::None,
            };
            Some((row.version_id, copy))
        })
        .collect())
}

/// What the copy of the file `name` is called: a scan and its copy lie in
/// the same folder of whoever downloads both.
pub(crate) fn name(name: &str) -> String {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    format!("{stem} (searchable).pdf")
}

/// Have the copy of `version`, a Document and a number, made for `user`, who
/// holds the `download` ability: the handler has checked it. One that is
/// there, or on its way, is not made twice.
///
/// # Errors
///
/// 404 when the person cannot open the Document or may not know of this
/// Version; a validation error on `copy` when there can be none of it; or the
/// database's or the queue's error.
pub async fn ask(company: Ulid, user: i64, version: (Ulid, i32)) -> laravel::Result<()> {
    let version = access::within(company, user, async |tx, gate| {
        let version = serving::may_open(tx, gate, version).await?;
        match of(tx, &[version]).await?.get(&version) {
            None => invalid!(copy => NOT_FOR_THIS),
            Some(Copy::Making | Copy::Ready) => return Ok(None),
            Some(Copy::None | Copy::Failed) => {}
        }
        db::query!(
            tx,
            "INSERT INTO searchable_copies (company_id, version_id) VALUES ({company}, {version})
             ON CONFLICT (company_id, version_id) DO UPDATE SET state = 'waiting'"
        )
        .insert()
        .await?;
        Ok(Some(version))
    })
    .await?;
    let Some(version_id) = version else {
        return Ok(());
    };
    let sent = MakeSearchable {
        company_id: company,
        version_id,
    }
    .dispatch()
    .await;
    if let Err(error) = sent {
        tenancy::within(company, async |tx| failed(tx, version_id).await).await?;
        return Err(error);
    }
    Ok(())
}

#[derive(db::FromRow)]
struct Work {
    storage_key: String,
    sha256: String,
    media_type: String,
    filename: String,
    document_id: Ulid,
}

/// Make the copy of `version` that someone waits for, on the worker.
///
/// # Errors
///
/// Returns the storage, disk or database error, or that no container can be
/// started here: the job tries again.
pub async fn make(
    storage: &Storage,
    tools: &Tools,
    (company, version): (Ulid, Ulid),
) -> laravel::Result<()> {
    let work = tenancy::within_for_worker(company, async |tx| {
        // As when it was asked for: much may have changed since.
        let asked = of(tx, &[version]).await?;
        if asked.get(&version) != Some(&Copy::Making) {
            failed(tx, version).await?;
            return Ok(None);
        }
        let mut read = reading::placed(tx, &[version]).await?;
        let work = db::query!(
            tx,
            "SELECT o.storage_key, o.sha256, o.media_type, o.filename, v.document_id
             FROM versions v
             JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
             WHERE v.id = {version}"
        )
        .select_one_as::<Work>()
        .await?;
        let folder = Folder::of(tx, company).await?;
        Ok(work
            .zip(read.pop())
            .map(|(work, read)| (work, read, folder)))
    })
    .await?;
    let Some((work, read, folder)) = work else {
        return Ok(());
    };
    let place = tempfile::tempdir()?;
    let (file, copy) = (place.path().join("file"), place.path().join("copy"));
    let made = if reading::fetch(storage, (&work.storage_key, &work.sha256), &file).await? {
        write(
            tools,
            (company, version),
            (&work, read.pages),
            (&file, &copy),
        )
        .await?
    } else {
        // The regular checks tell whoever must know (W5.3).
        Err(Ending::Unreadable)
    };
    let (sha256, size) = match made {
        Ok(made) => made,
        Err(ending) => {
            tracing::warn!(%company, %version, ?ending, "A searchable copy could not be made");
            return give_up(company, version).await;
        }
    };
    let key = storage
        .put_derived((&folder, work.document_id), &copy, MEDIA_TYPE)
        .await?;
    match keep((company, version), read.read_at, (&key, &sha256, size)).await {
        // The one from before is in the way of nothing, and nobody wants it.
        Ok(Some(before)) => {
            for key in before {
                storage.drop_derived(&key).await?;
            }
            Ok(())
        }
        Ok(None) => storage.drop_derived(&key).await,
        Err(error) => {
            storage.drop_derived(&key).await?;
            Err(error)
        }
    }
}

/// Write the copy of `file` at `copy`. Returns its hash and its size, or why
/// there is none.
async fn write(
    tools: &Tools,
    of: (Ulid, Ulid),
    (work, pages): (&Work, i32),
    (file, copy): (&std::path::Path, &std::path::Path),
) -> laravel::Result<Result<(String, i64), Ending>> {
    let how = match reading::how(&work.media_type) {
        Some(how @ (How::Pdf | How::Photo)) => how,
        _ => return Ok(Err(Ending::Unreadable)),
    };
    let mut out = tokio::fs::File::create(copy).await?;
    let mut hash = Sha256::new();
    let mut size = 0;
    let mut pdf = PdfA::new(&work.filename, laravel::now().timestamp());
    let pages = u32::try_from(pages)?;
    let mut done = 0;
    while done < pages {
        let last = pages.min(done + AT_A_TIME);
        // Gone after its pages are written, for a long file has many.
        let place = tempfile::tempdir()?;
        let sheets = reading::sheets(tools, of, how, file, place.path(), (done + 1, last)).await?;
        let sheets = match sheets {
            Ok(sheets) => sheets,
            Err(ending) => return Ok(Err(ending)),
        };
        for sheet in sheets {
            let jpeg = tokio::fs::read(&sheet.jpeg).await?;
            if pdf.page(&jpeg, sheet.wide, &sheet.words).is_err() {
                return Ok(Err(Ending::Unreadable));
            }
        }
        done = last;
        if done == pages {
            pdf.finish()?;
        }
        let bytes = pdf.take();
        hash.update(&bytes);
        size += i64::try_from(bytes.len())?;
        out.write_all(&bytes).await?;
    }
    out.flush().await?;
    Ok(Ok((hex::encode(hash.finalize()), size)))
}

#[derive(db::FromRow)]
struct Before {
    storage_key: String,
}

/// Record the file at `key` as the copy of `version`, with its text of
/// `read_at`. Returns the names of
/// the one it takes the place of; none when nobody waits for it any more.
async fn keep(
    (company, version): (Ulid, Ulid),
    read_at: i64,
    (key, sha256, size): (&str, &str, i64),
) -> laravel::Result<Option<Vec<String>>> {
    let id = str::ulid();
    tenancy::within_for_worker(company, async |tx| {
        let waited = db::query!(
            tx,
            "UPDATE searchable_copies SET state = 'ready', text_of = timestamptz 'epoch' + {read_at} * interval '1 microsecond'
             WHERE version_id = {version} AND state = 'waiting'"
        )
        .update()
        .await?;
        if waited == 0 {
            return Ok(None);
        }
        let before = db::query!(
            tx,
            "DELETE FROM derived_files WHERE version_id = {version} AND kind = 'searchable' RETURNING storage_key"
        )
        .select_as::<Before>()
        .await?;
        db::query!(
            tx,
            "INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, sha256, size_bytes, media_type)
             VALUES ({company}, {id}, {version}, 'searchable', {key}, {sha256}, {size}, {MEDIA_TYPE})"
        )
        .insert()
        .await?;
        Ok(Some(before.into_iter().map(|row| row.storage_key).collect()))
    })
    .await
}

/// No copy could be made of `version`: whoever waits for it is told so.
///
/// # Errors
///
/// Returns the database's error.
pub async fn give_up(company: Ulid, version: Ulid) -> laravel::Result<()> {
    tenancy::within_for_worker(company, async |tx| failed(tx, version).await).await
}

async fn failed(tx: &mut Transaction<'_>, version: Ulid) -> laravel::Result<()> {
    db::query!(
        tx,
        "UPDATE searchable_copies SET state = 'failed' WHERE version_id = {version} AND state = 'waiting'"
    )
    .update()
    .await?;
    Ok(())
}
