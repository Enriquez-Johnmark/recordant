//! Files whose text is read (W4.1), and what was kept of it.

use std::time::Duration;

use app::reading::{self, Turn};
use app::storage::{Folder, Marks, Storage};
use app::tenancy;
use app::testing::look_alike::Pair;
use app::tools::Tools;
use app::versions;
use laravel::db;
use laravel::str::{self, Ulid};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

pub const AN_HOUR: Duration = Duration::from_secs(3600);

pub fn storage() -> Storage {
    laravel::config().section::<Storage>().clone()
}

pub fn tools() -> Tools {
    Tools::clone(laravel::config().section::<Tools>())
}

pub fn sample(name: &str) -> Vec<u8> {
    std::fs::read(format!("tests/files/{name}")).expect("the sample")
}

/// A Version of A's last Document with `content` as its file.
pub async fn version_of(
    pair: &Pair,
    content: &[u8],
    media_type: &'static str,
    marks: Marks,
) -> laravel::Result<Ulid> {
    let (a, document) = (pair.a.company, *pair.a.documents.last().expect("one"));
    let place = TempDir::new()?;
    let file = place.path().join("file");
    std::fs::write(&file, content)?;
    let folder = tenancy::within(a, async |tx| Folder::of(tx, a).await).await?;
    let stored = storage()
        .put_original(
            (&folder, document),
            &file,
            hex::encode(Sha256::digest(content)),
            i64::try_from(content.len())?,
            media_type,
            marks,
        )
        .await?;
    let version = tenancy::within(a, async |tx| {
        versions::add(tx, a, document, &stored, "file", Some(pair.both.id), None).await
    });
    Ok(version.await?.id)
}

/// How far the reading is: state, pages, pages done and the reason.
pub type Progress = Option<(String, Option<i32>, i32, Option<String>)>;

pub async fn progress(version: Ulid) -> laravel::Result<Progress> {
    let row = db::query!(
        "SELECT state, pages, pages_done, reason FROM version_texts WHERE version_id = {version}"
    )
    .select_one()
    .await?;
    row.map(|row| {
        Ok((
            row.try_get("state")?,
            row.try_get("pages")?,
            row.try_get("pages_done")?,
            row.try_get("reason")?,
        ))
    })
    .transpose()
}

pub fn read_whole(pages: i32) -> Progress {
    Some(("read".to_owned(), Some(pages), pages, None))
}

/// Each page's words, where they came from and how sure the reader was.
pub async fn pages(version: Ulid) -> laravel::Result<Vec<(String, String, Option<i16>)>> {
    let rows = db::query!(
        "SELECT body, read_from, sure FROM page_texts WHERE version_id = {version} ORDER BY page"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            Ok((
                row.try_get("body")?,
                row.try_get("read_from")?,
                row.try_get("sure")?,
            ))
        })
        .collect()
}

pub async fn read(pair: &Pair, version: Ulid) -> laravel::Result<Turn> {
    reading::read(&storage(), &tools(), (pair.a.company, version), AN_HOUR).await
}

/// Make the file of the scans of `document` ([`copied_scan`]) one with a
/// password, whose copy without it is there (W14.7), as the superuser.
pub async fn unlocked(document: Ulid) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SET LOCAL session_replication_role = replica")
            .statement()
            .await?;
        db::query!(
            tx,
            "UPDATE original_files SET unchecked = 'password'
             WHERE version_id IN (SELECT id FROM versions WHERE document_id = {document})"
        )
        .update()
        .await?;
        db::query!(
            tx,
            "UPDATE derived_files SET kind = 'unlocked' WHERE kind = 'searchable'
             AND version_id IN (SELECT id FROM versions WHERE document_id = {document})"
        )
        .update()
        .await?;
        tx.query("SET LOCAL session_replication_role = origin")
            .statement()
            .await?;
        db::query!(
            tx,
            "INSERT INTO unlockings (company_id, version_id, state, asked_by)
             SELECT v.company_id, v.id, 'ready', v.created_by FROM versions v
             JOIN derived_files d ON d.company_id = v.company_id AND d.version_id = v.id
             WHERE v.document_id = {document} AND d.kind = 'unlocked'"
        )
        .insert()
        .await?;
        Ok(())
    })
    .await
}

/// Add the next Version of a document: a scan of one page that was read,
/// with the searchable copy someone asked for (W9.5). Neither file is in
/// storage.
pub async fn copied_scan(company: Ulid, document: Ulid, created_by: i64) -> laravel::Result<Ulid> {
    let (id, copy) = (str::ulid(), str::ulid());
    db::query!(
        "INSERT INTO original_files (company_id, version_id, storage_key, sha256, size_bytes, media_type, filename, digitally_signed)
         VALUES ({company}, {id}, (SELECT storage_folder || '/' || {id} FROM companies WHERE id = {company}), repeat('a', 64), 10, 'application/pdf', 'scan.pdf', false)"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO versions (company_id, id, document_id, created_by)
         VALUES ({company}, {id}, {document}, {created_by})"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO version_texts (company_id, version_id, state, pages, pages_done, updated_at)
         VALUES ({company}, {id}, 'read', 1, 1, '2026-12-01')"
    )
    .insert()
    .await?;
    db::query!(
        "WITH page AS (INSERT INTO page_texts (company_id, version_id, page, body, read_from, sure)
             VALUES ({company}, {id}, 1, 'Lease', 'picture', 98) RETURNING company_id, version_id, page)
         INSERT INTO page_places (company_id, version_id, page, places)
         SELECT company_id, version_id, page, '[[\"Lease\", 1000, 1000, 0, 2000, 200]]' FROM page"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO searchable_copies (company_id, version_id, state, text_of)
         VALUES ({company}, {id}, 'ready', '2026-12-01')"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO derived_files (company_id, id, version_id, kind, storage_key, sha256, size_bytes, media_type)
         VALUES ({company}, {copy}, {id}, 'searchable', (SELECT storage_folder || '/' || {copy} FROM companies WHERE id = {company}), repeat('c', 64), 12, 'application/pdf')"
    )
    .insert()
    .await?;
    Ok(id)
}
