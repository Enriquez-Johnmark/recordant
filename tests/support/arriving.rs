//! Files on their way in, without the browser that sends them: as the web
//! server leaves them for the scan.

use app::jobs::ScanUpload;
use app::models::User;
use app::storage::{Folder, Storage, s3_error};
use app::tenancy;
use app::testing::fixtures;
use laravel::db;
use laravel::str::Ulid;

/// A file that needs no part of an upload but its content: in quarantine, as
/// the web server leaves it when all of it was sent.
pub async fn sent(
    company: Ulid,
    user: &User,
    name: &str,
    content: &[u8],
    for_document: Option<Ulid>,
) -> laravel::Result<Ulid> {
    let upload = fixtures::upload(company, user.id, name, "quarantined", None).await?;
    db::query!(
        "UPDATE uploads u SET storage_key = c.storage_folder || '/' || u.id, for_document_id = {for_document}
         FROM companies c WHERE c.id = u.company_id AND u.id = {upload}"
    )
    .update()
    .await?;
    replace(upload, content).await?;
    Ok(upload)
}

pub async fn key_of(upload: Ulid) -> laravel::Result<String> {
    let key = db::query!("SELECT storage_key FROM uploads WHERE id = {upload}")
        .scalar()
        .await?;
    Ok(key.expect("the upload"))
}

/// Put `content` in quarantine as the file of `upload`, whatever was there.
pub async fn replace(upload: Ulid, content: &[u8]) -> laravel::Result<()> {
    let size = i64::try_from(content.len()).expect("a small file");
    db::query!("UPDATE uploads SET size_bytes = {size} WHERE id = {upload}")
        .update()
        .await?;
    let config = laravel::config();
    let storage = config.section::<Storage>();
    storage
        .quarantine()?
        .put_object()
        .bucket(&storage.quarantine_bucket)
        .key(key_of(upload).await?)
        .body(content.to_vec().into())
        .send()
        .await
        .map_err(s3_error)?;
    Ok(())
}

/// How many files the originals bucket holds for the company, in any copy.
pub async fn originals(company: Ulid) -> laravel::Result<usize> {
    let folder = tenancy::within(company, async |tx| Folder::of(tx, company).await).await?;
    let config = laravel::config();
    let storage = config.section::<Storage>();
    let copies = storage
        .originals()?
        .list_object_versions()
        .bucket(&storage.originals_bucket)
        .prefix(folder.prefix())
        .send()
        .await
        .map_err(s3_error)?;
    Ok(copies.versions().len() + copies.delete_markers().len())
}

pub const fn scan(company_id: Ulid, upload_id: Ulid) -> ScanUpload {
    ScanUpload {
        company_id,
        upload_id,
    }
}
