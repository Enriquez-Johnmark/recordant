//! Runs on the worker, never in the web process (D-122 criterion 2).
//!
//! Reads the quarantined file, hashes it, checks what it really is and, for a
//! PDF, whether it is digitally signed (W2.11), then
//! copies it into the originals bucket (whose keys only the worker holds) and
//! records the document, its first Version with its Original file (W2.1) and a
//! log entry under the company guard. Rejected files stay in quarantine for review and expiry.
//!
//! A file sent as a new Version (W2.13, D-158) goes to its Document instead,
//! if the person can still add one now that the checks are done. One attached
//! on a Contact's or a Project's page (W6.4, D-180) is filed at once, if it
//! still can be, and otherwise waits in the Inbox.
//!
//! Not in the spike: the antivirus scan (ClamAV) and OCR. They slot in here,
//! between hashing and the copy, in Stage 2 and Stage 4.

use laravel::config::Section;
use laravel::db::{self, Transaction};
use laravel::queue::{Queueable, job};
use laravel::str::{self, Ulid};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::access;
use crate::activity::{self, Event};
use crate::attaching;
use crate::http::handlers::uploads::Upload;
use crate::jobs::RemoveFiles;
use crate::signatures;
use crate::storage::{Folder, Storage, s3_error};
use crate::tenancy;
use crate::versions;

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
        None if is_text(head, actual_size) => Ok("text/plain"),
        None => Err("This file's type wasn't recognised.".to_owned()),
    }
}

/// Whether `head`, the start of a file of `size` bytes, is UTF-8 text. Where
/// the file goes on, its last letter may be cut in the middle.
fn is_text(head: &[u8], size: i64) -> bool {
    match std::str::from_utf8(head) {
        Ok(_) => true,
        Err(error) => {
            error.error_len().is_none() && usize::try_from(size).is_ok_and(|size| size > head.len())
        }
    }
}

/// Whether the upload still waits for its check, held until the transaction
/// ends: another run of the job may have handled it, or it is gone with its
/// Document (W2.10).
async fn waits(tx: &mut Transaction<'_>, upload: Ulid) -> laravel::Result<bool> {
    let waiting: Option<Ulid> = db::query!(
        tx,
        "SELECT id FROM uploads WHERE id = {upload} AND status = 'quarantined' FOR UPDATE"
    )
    .scalar()
    .await?;
    Ok(waiting.is_some())
}

/// Refuse the upload for `reason`, which its uploader reads.
async fn reject(
    tx: &mut Transaction<'_>,
    company: Ulid,
    upload: &Upload,
    sha256: &str,
    reason: &str,
) -> laravel::Result<()> {
    db::query!(
        tx,
        "UPDATE uploads SET status = 'rejected', sha256 = {sha256}, reject_reason = {reason}, updated_at = now()
         WHERE id = {upload.id}"
    )
    .update()
    .await?;
    activity::record(
        tx,
        company,
        Some(upload.user_id),
        &Event::UploadRejected {
            upload: upload.id,
            filename: &upload.filename,
            reason,
        },
    )
    .await
}

/// The Document an upload to the Inbox becomes, named after its file.
async fn new_document(
    tx: &mut Transaction<'_>,
    company: Ulid,
    document: Ulid,
    upload: &Upload,
) -> laravel::Result<()> {
    db::query!(
        tx,
        "INSERT INTO documents (company_id, id, title, created_by) VALUES ({company}, {document}, {upload.filename}, {upload.user_id})"
    )
    .insert()
    .await?;
    Ok(())
}

#[job(name = "uploads.scan", queue = "scan", tries = 3)]
impl ScanUpload {
    async fn handle(self, storage: Section<Storage>) -> laravel::Result<()> {
        let company = self.company_id;
        let found =
            tenancy::within_for_worker(company, async |tx| Upload::found(tx, self.upload_id).await);
        let Some(upload) = found.await? else {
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
        let mut signature = signatures::Finder::default();
        let mut size: i64 = 0;
        while let Some(chunk) = object.body.next().await {
            let chunk = chunk.map_err(s3_error)?;
            hasher.update(&chunk);
            signature.read(&chunk);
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
                tenancy::within_for_worker(company, async |tx| {
                    if !waits(tx, upload.id).await? {
                        return Ok(());
                    }
                    reject(tx, company, &upload, &sha256, &reason).await
                })
                .await?;
                return Ok(());
            }
        };

        // Its Document is known before the file is stored, whose name says
        // which files belong together (W3.1, D-188). An attempt that fails
        // from here on leaves a file that the nightly sweep takes away.
        let document = upload.for_document_id.unwrap_or_else(str::ulid);
        let folder =
            tenancy::within_for_worker(company, async |tx| Folder::of(tx, company).await).await?;
        // Object before row (D-075): the receipt exists only once the file
        // is stored, and the Version cannot be recorded without it.
        // Only a PDF can be asked whether it is signed (W2.11, D-159).
        let signed = (mime_type == "application/pdf").then(|| signature.found());
        let stored = storage
            .put_original(
                (&folder, document),
                temp.path(),
                sha256.clone(),
                size,
                mime_type,
                signed,
            )
            .await?;

        tenancy::within_for_worker(company, async |tx| {
            // The Document first, as everything that changes one holds it.
            let refused = match upload.for_document_id {
                Some(document) => access::cannot_add_version(tx, upload.user_id, document).await?,
                None => None,
            };
            let waiting = waits(tx, upload.id).await?;
            if !waiting || refused.is_some() {
                if let (true, Some(reason)) = (waiting, refused) {
                    reject(tx, company, &upload, &sha256, reason).await?;
                }
                // No row names the file just stored. It never was a record,
                // and its Document may just have been erased: no copy stays.
                RemoveFiles {
                    company_id: company,
                    keys: vec![stored.key().to_owned()],
                    every_copy: true,
                    erased_document: None,
                }
                .dispatch()
                .await?;
                return Ok(());
            }

            if upload.for_document_id.is_none() {
                new_document(tx, company, document, &upload).await?;
            }
            let version = versions::add(
                tx,
                company,
                document,
                &stored,
                &upload.filename,
                Some(upload.user_id),
            )
            .await?;
            storage.still_there(&stored).await?;
            db::query!(
                tx,
                "UPDATE uploads SET status = 'clean', sha256 = {sha256}, document_id = {document}, updated_at = now()
                 WHERE id = {upload.id}"
            )
            .update()
            .await?;
            let event = if upload.for_document_id.is_some() {
                Event::VersionAdded {
                    version: version.id,
                    number: version.number,
                    upload: upload.id,
                    filename: &upload.filename,
                    sha256: &sha256,
                    size,
                }
            } else {
                Event::DocumentUploaded {
                    document,
                    upload: upload.id,
                    filename: &upload.filename,
                    sha256: &sha256,
                    size,
                }
            };
            activity::record(tx, company, Some(upload.user_id), &event).await?;
            if upload.for_document_id.is_none() {
                let from = (upload.id, upload.user_id);
                attaching::file(tx, company, from, document, &upload.filename).await?;
            }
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
