//! Runs on the worker, never in the web process (D-122 criterion 2).
//!
//! Reads the quarantined file, hashes it, checks what it really is, then
//! copies it into the documents bucket (whose keys only the worker holds) and
//! records the document, its first version and a log entry under the company
//! guard. Rejected files stay in quarantine for review and expiry.
//!
//! Not in the spike: the antivirus scan (ClamAV) and OCR. They slot in here,
//! between hashing and the copy, in Stage 2 and Stage 4.

use aws_sdk_s3::primitives::ByteStream;
use laravel::config::Section;
use laravel::db;
use laravel::queue::{Queueable, job};
use laravel::str::{self, Ulid};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::http::handlers::uploads::Upload;
use crate::storage::{Storage, s3_error};
use crate::tenancy;

#[derive(Queueable)]
pub struct ScanUpload {
    pub company_id: Ulid,
    pub upload_id: Ulid,
}

/// File types the spike accepts, by their real content (not their name).
const ALLOWED: &[&str] = &[
    "application/pdf",
    "image/jpeg",
    "image/png",
    "image/tiff",
    "image/webp",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
];

/// What the file really is, judged from its first bytes, or why it's refused.
///
/// # Errors
///
/// Returns the reason to show the uploader when the file is refused.
pub fn check_file(
    head: &[u8],
    actual_size: i64,
    declared_size: i64,
) -> Result<&'static str, String> {
    if actual_size != declared_size {
        return Err(format!(
            "The file is {actual_size} bytes, but {declared_size} were expected."
        ));
    }
    if actual_size == 0 {
        return Err("The file is empty.".to_owned());
    }

    match infer::get(head) {
        Some(kind) if ALLOWED.contains(&kind.mime_type()) => Ok(kind.mime_type()),
        Some(kind) => Err(format!(
            "Files of type {} aren't accepted.",
            kind.mime_type()
        )),
        None if std::str::from_utf8(head).is_ok()
            || head.len() == 8192 && std::str::from_utf8(&head[..8188]).is_ok() =>
        {
            Ok("text/plain")
        }
        None => Err("This file's type wasn't recognised.".to_owned()),
    }
}

#[job(name = "uploads.scan", queue = "scan", tries = 3)]
impl ScanUpload {
    async fn handle(self, storage: Section<Storage>) -> laravel::Result<()> {
        let company = self.company_id;
        let Some(upload) = Upload::find(company, self.upload_id).await? else {
            return Ok(());
        };
        if upload.status != "quarantined" {
            return Ok(()); // Already handled: jobs may run more than once.
        }

        let quarantine = storage.quarantine()?;
        let mut object = quarantine
            .get_object()
            .bucket(&storage.quarantine_bucket)
            .key(&upload.storage_key)
            .send()
            .await
            .map_err(s3_error)?;

        // Stream to a private temp file while hashing; files can be gigabytes.
        let temp = tempfile::NamedTempFile::new()?;
        let mut file = tokio::fs::File::create(temp.path()).await?;
        let mut hasher = Sha256::new();
        let mut head = Vec::with_capacity(8192);
        let mut size: i64 = 0;
        while let Some(chunk) = object.body.next().await {
            let chunk = chunk.map_err(s3_error)?;
            hasher.update(&chunk);
            if head.len() < 8192 {
                let take = (8192 - head.len()).min(chunk.len());
                head.extend_from_slice(&chunk[..take]);
            }
            size += i64::try_from(chunk.len()).unwrap_or(i64::MAX);
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        drop(file);
        let sha256 = hex::encode(hasher.finalize());

        let mime_type = match check_file(&head, size, upload.size_bytes) {
            Ok(mime_type) => mime_type,
            Err(reason) => {
                tenancy::within(company, async |tx| {
                    db::query!(
                        tx,
                        "UPDATE uploads SET status = 'rejected', sha256 = {sha256}, reject_reason = {reason}, updated_at = now()
                         WHERE id = {upload.id}"
                    )
                    .update()
                    .await?;
                    let detail = serde_json::json!({ "filename": upload.filename, "reason": reason }).to_string();
                    let entry = str::ulid();
                    db::query!(
                        tx,
                        "INSERT INTO activity_log (company_id, id, actor_id, action, subject_type, subject_id, detail)
                         VALUES ({company}, {entry}, {upload.user_id}, 'upload.rejected', 'upload', {upload.id}, {detail}::jsonb)"
                    )
                    .insert()
                    .await?;
                    Ok(())
                })
                .await?;
                return Ok(());
            }
        };

        // Content-addressed inside the company, so a retry writes the same key.
        let clean_key = format!("{company}/{}/{sha256}", &sha256[..2]);
        storage
            .documents()?
            .put_object()
            .bucket(&storage.documents_bucket)
            .key(&clean_key)
            .content_type(mime_type)
            .body(ByteStream::from_path(temp.path()).await.map_err(s3_error)?)
            .send()
            .await
            .map_err(s3_error)?;

        tenancy::within(company, async |tx| {
            let document = str::ulid();
            db::query!(
                tx,
                "INSERT INTO documents (company_id, id, title, created_by) VALUES ({company}, {document}, {upload.filename}, {upload.user_id})"
            )
            .insert()
            .await?;
            db::query!(
                tx,
                "INSERT INTO document_versions (company_id, document_id, version, storage_key, sha256, size_bytes, mime_type, created_by)
                 VALUES ({company}, {document}, 1, {clean_key}, {sha256}, {size}, {mime_type}, {upload.user_id})"
            )
            .insert()
            .await?;
            db::query!(
                tx,
                "UPDATE uploads SET status = 'clean', sha256 = {sha256}, document_id = {document}, updated_at = now()
                 WHERE id = {upload.id}"
            )
            .update()
            .await?;
            let detail = serde_json::json!({ "upload": upload.id, "filename": upload.filename, "sha256": sha256, "size": size }).to_string();
            let entry = str::ulid();
            db::query!(
                tx,
                "INSERT INTO activity_log (company_id, id, actor_id, action, subject_type, subject_id, detail)
                 VALUES ({company}, {entry}, {upload.user_id}, 'document.uploaded', 'document', {document}, {detail}::jsonb)"
            )
            .insert()
            .await?;
            Ok(())
        })
        .await?;

        // Only after the records are committed: drop the quarantined copy.
        quarantine
            .delete_object()
            .bucket(&storage.quarantine_bucket)
            .key(&upload.storage_key)
            .send()
            .await
            .map_err(s3_error)?;

        Ok(())
    }
}
