//! Runs on the worker, never in the web process (D-122 criterion 2).
//!
//! Reads the quarantined file, hashes it, has the virus scanner look at it
//! (W3.3, D-193), checks what it really is and, for a PDF, whether it is
//! digitally signed (W2.11), then copies it into the originals bucket (whose keys only the worker holds) and
//! records the document, its first Version with its Original file (W2.1) and a
//! log entry under the company guard. Rejected files stay in quarantine for
//! 30 days (`jobs::ClearQuarantine`), and one that could not be checked
//! completely until an admin decides (`src/quarantine.rs`). When the scanner
//! or the file tools do not answer, the file waits: no answer is never a yes.
//!
//! A file sent as a new Version (W2.13, D-158) goes to its Document instead,
//! if the person can still add one now that the checks are done. One that we
//! make of a template (W14.10, D-217) is made here instead of fetched, and is
//! then checked like any other; so is a paper that was split off a scan
//! (W14.4, D-249), and one that came by email is taken out of it (W10.4). One attached
//! on a Contact's or a Project's page (W6.4, D-180) is filed at once, if it
//! still can be, and otherwise waits in the Inbox.

use std::io::BufReader;
use std::path::Path;

use aws_sdk_s3::primitives::ByteStream;
use laravel::config::Section;
use laravel::db::{self, Transaction};
use laravel::queue::{Attempt, Queueable, job};
use laravel::str::{self, Ulid};
use laravel::time::ToSpan;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::access;
use crate::activity::{self, Event};
use crate::antivirus::{self, Antivirus, Verdict};
use crate::attaching;
use crate::duplicates;
use crate::fact_proposals;
use crate::formats::{self, Kept, Treatment};
use crate::http::handlers::uploads::Upload;
use crate::imports;
use crate::jobs::{MakePictures, ReadVersion};
use crate::portal::{self, Sender};
use crate::quarantine::{self, Unchecked};
use crate::reading;
use crate::scan_mail;
use crate::signatures;
use crate::splitting::{self, Cut};
use crate::storage::{Folder, Marks, Storage, s3_error};
use crate::templates;
use crate::tenancy;
use crate::tools::{self, Ending, Task, Tools};
use crate::versions;

#[derive(Queueable)]
pub struct ScanUpload {
    pub company_id: Ulid,
    pub upload_id: Ulid,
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
    sha256: Option<&str>,
    reason: &str,
) -> laravel::Result<()> {
    db::query!(
        tx,
        "UPDATE uploads SET status = 'rejected', sha256 = {sha256}, reject_reason = {reason}, updated_at = now()
         WHERE id = {upload.id}"
    )
    .update()
    .await?;
    let by = portal::sender(tx, upload.id, upload.user_id).await?;
    activity::record_sent(
        tx,
        company,
        by,
        &Event::UploadRejected {
            upload: upload.id,
            filename: &upload.filename,
            reason,
        },
    )
    .await
}

/// The same when there was no file to make it of.
async fn refuse(company: Ulid, upload: &Upload, why: &str) -> laravel::Result<()> {
    tenancy::within_for_worker(company, async |tx| {
        if waits(tx, upload.id).await? {
            reject(tx, company, upload, None, why).await?;
        }
        Ok(())
    })
    .await
}

/// Refuse the upload for its `virus`. The web server tells the people who
/// must know (`quarantine::tell_of_viruses`).
async fn infected(
    tx: &mut Transaction<'_>,
    company: Ulid,
    upload: &Upload,
    sha256: &str,
    virus: &str,
) -> laravel::Result<()> {
    let reason = quarantine::VIRUS;
    db::query!(
        tx,
        "UPDATE uploads
         SET status = 'rejected', sha256 = {sha256}, reject_reason = {reason}, virus = {virus},
             accepted_by = NULL, released_at = NULL, updated_at = now()
         WHERE id = {upload.id}"
    )
    .update()
    .await?;
    let event = Event::UploadInfected {
        upload: upload.id,
        filename: &upload.filename,
        virus,
        sha256,
    };
    let by = portal::sender(tx, upload.id, upload.user_id).await?;
    activity::record_sent(tx, company, by, &event).await
}

/// Hold the upload until an admin decides (D-048).
async fn hold(
    tx: &mut Transaction<'_>,
    company: Ulid,
    upload: &Upload,
    sha256: &str,
    why: Unchecked,
) -> laravel::Result<()> {
    let (held_for, reason) = (why.name(), why.held());
    db::query!(
        tx,
        "UPDATE uploads
         SET status = 'held', sha256 = {sha256}, held_for = {held_for}, reject_reason = {reason},
             accepted_by = NULL, updated_at = now()
         WHERE id = {upload.id}"
    )
    .update()
    .await?;
    let event = Event::UploadHeld {
        upload: upload.id,
        filename: &upload.filename,
        held_for,
        sha256,
    };
    let by = portal::sender(tx, upload.id, upload.user_id).await?;
    activity::record_sent(tx, company, by, &event).await
}

/// The Document an upload to the Inbox becomes.
async fn new_document(
    tx: &mut Transaction<'_>,
    company: Ulid,
    document: Ulid,
    upload: &Upload,
    title: &str,
) -> laravel::Result<()> {
    db::query!(
        tx,
        "INSERT INTO documents (company_id, id, title, created_by) VALUES ({company}, {document}, {title}, {upload.user_id})"
    )
    .insert()
    .await?;
    Ok(())
}

/// How long until the scanner is asked again: a minute more each time, and at
/// most ten.
fn wait(attempt: &Attempt, why: &laravel::Error) {
    tracing::warn!(error = %why, "A file waits: it cannot be checked now");
    attempt.release(i64::from(attempt.number()).clamp(1, 10).minutes());
}

/// What the checks say of a file.
enum Found {
    Virus(String),
    /// For this reason, which its sender reads.
    Refused(String),
    /// Of this kind, and why it could not be checked completely, if so.
    Accepted(&'static str, Option<Unchecked>),
}

/// The checks of the file at `file`, the virus scanner's first. `encrypted`
/// says whether a PDF names encryption.
///
/// # Errors
///
/// The outer error is our own; the inner one says that the scanner or the
/// file tools gave no answer, so the file must wait.
async fn check(
    antivirus: &Antivirus,
    tools: &Tools,
    file: &Path,
    upload: &Upload,
    encrypted: bool,
) -> laravel::Result<laravel::Result<Found>> {
    let verdict = match antivirus::scan(antivirus, file).await {
        Ok(verdict) => verdict,
        Err(error) => return Ok(Err(error)),
    };
    let mut unchecked = None;
    match verdict {
        Verdict::Clean => {}
        // Let through by our staff, for this very content.
        Verdict::Infected(_) if upload.released => {}
        Verdict::Infected(virus) => return Ok(Ok(Found::Virus(virus))),
        Verdict::Unfinished => unchecked = Some(Unchecked::Unfinished),
    }

    // What it really is (W3.4), away from the threads that serve others: the
    // lists in a large archive are read from the disk.
    let copy = std::fs::File::open(file)?;
    let (name, declared) = (upload.filename.clone(), upload.size_bytes);
    let judged = tokio::task::spawn_blocking(move || {
        formats::judge(&mut BufReader::new(copy), &name, declared)
    });
    let format = match judged.await?? {
        Ok(format) => format,
        Err(reason) => return Ok(Ok(Found::Refused(reason))),
    };
    if format.treatment == Treatment::KeptOnly(Kept::Password) {
        unchecked = Some(Unchecked::Password);
    } else if encrypted && format.media_type == PDF {
        // Many encrypted PDFs open for everyone and only ask not to be
        // printed. Whether this one does, a real reader says.
        let parts = file.with_file_name("parts");
        tokio::fs::create_dir(&parts).await?;
        match tools::run(tools, Task::CountPages, file, &parts).await {
            Ok(Ending::Made(_)) => {}
            Ok(Ending::NeedsPassword) => unchecked = Some(Unchecked::Password),
            Ok(_) => unchecked = Some(Unchecked::Unfinished),
            Err(error) => return Ok(Err(error)),
        }
    }
    Ok(Ok(Found::Accepted(format.media_type, unchecked)))
}

const PDF: &str = "application/pdf";

// A 1 GB file is read from one bucket and written to another (W3.2). While
// the scanner does not answer the file waits, for as long as storage keeps it
// (D-193); a job that fails for another reason is tried five times, and then
// the file waits for us, who are told (`src/alerts.rs`).
#[job(
    name = "uploads.scan",
    queue = "scan",
    retry_for = 30.days(),
    max_errors = 5,
    backoff = [10.seconds(), 1.minutes(), 10.minutes()],
    timeout = 30.minutes(),
)]
impl ScanUpload {
    async fn handle(
        self,
        attempt: &Attempt,
        storage: Section<Storage>,
        antivirus: Section<Antivirus>,
        tools: Section<Tools>,
    ) -> laravel::Result<()> {
        let company = self.company_id;
        let found =
            tenancy::within_for_worker(company, async |tx| Upload::found(tx, self.upload_id).await);
        let Some(mut upload) = found.await? else {
            return Ok(());
        };
        if upload.status != "quarantined" {
            return Ok(()); // Already handled: jobs may run more than once.
        }
        // Before the file is fetched, which may be 1 GB.
        if let Err(error) = antivirus::ready(&antivirus).await {
            wait(attempt, &error);
            return Ok(());
        }

        let folder = tempfile::tempdir()?;
        let copy = folder.path().join("file");
        let making =
            tenancy::within_for_worker(company, async |tx| templates::making(tx, upload.id).await)
                .await?;
        let cutting =
            tenancy::within_for_worker(company, async |tx| splitting::cutting(tx, upload.id).await)
                .await?;
        let taking =
            tenancy::within_for_worker(company, async |tx| scan_mail::taking(tx, upload.id).await)
                .await?;
        let mut content = if let Some(cutting) = &cutting {
            match splitting::cut(&storage, &tools, cutting, folder.path()).await? {
                Cut::Made(paper) => {
                    let size = tokio::fs::metadata(&paper).await?.len();
                    upload.size_bytes = i64::try_from(size).unwrap_or(i64::MAX);
                    ByteStream::from_path(paper).await?
                }
                Cut::Wait(error) => {
                    wait(attempt, &error);
                    return Ok(());
                }
                Cut::Refused(why) => return refuse(company, &upload, why).await,
            }
        } else if let Some(making) = &making {
            match templates::make(&storage, company, upload.user_id, making, &copy).await? {
                Ok(made) => {
                    upload.size_bytes = i64::try_from(made.len()).unwrap_or(i64::MAX);
                    ByteStream::from(made)
                }
                Err(why) => return refuse(company, &upload, why).await,
            }
        } else if let Some(taking) = &taking {
            match scan_mail::content(&storage, taking, upload.size_bytes).await? {
                Some(file) => ByteStream::from(file),
                None => return refuse(company, &upload, scan_mail::GONE).await,
            }
        } else {
            storage.quarantined(&upload.storage_key).await?
        };

        // Stream to a file in a folder only we can open, while hashing; files
        // can be gigabytes.
        let mut file = tokio::fs::File::create(&copy).await?;
        let mut hasher = Sha256::new();
        let mut signature = signatures::Finder::default();
        let mut encryption = signatures::Finder::encryption();
        let mut size: i64 = 0;
        while let Some(chunk) = content.next().await {
            let chunk = chunk.map_err(s3_error)?;
            hasher.update(&chunk);
            signature.read(&chunk);
            encryption.read(&chunk);
            size += i64::try_from(chunk.len()).unwrap_or(i64::MAX);
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        drop(file);
        let sha256 = hex::encode(hasher.finalize());

        // What someone let through is one content, never whatever is there.
        if upload.sha256.as_ref() != Some(&sha256) {
            upload.accepted = false;
            upload.released = false;
        }
        let checked = check(&antivirus, &tools, &copy, &upload, encryption.found()).await?;
        let (mime_type, unchecked) = match checked {
            Err(error) => {
                wait(attempt, &error);
                return Ok(());
            }
            Ok(Found::Accepted(mime_type, unchecked)) if unchecked.is_none() || upload.accepted => {
                (mime_type, unchecked)
            }
            Ok(found) => {
                return tenancy::within_for_worker(company, async |tx| {
                    if !waits(tx, upload.id).await? {
                        return Ok(());
                    }
                    match found {
                        Found::Virus(virus) => {
                            infected(tx, company, &upload, &sha256, &virus).await
                        }
                        Found::Refused(why) => {
                            reject(tx, company, &upload, Some(&sha256), &why).await
                        }
                        Found::Accepted(_, why) => {
                            let why = why.unwrap_or(Unchecked::Unfinished);
                            hold(tx, company, &upload, &sha256, why).await
                        }
                    }
                })
                .await;
            }
        };

        // Its Document is known before the file is stored, whose name says
        // which files belong together (W3.1, D-188). An attempt that fails
        // from here on leaves a file that the nightly sweep takes away.
        let document = upload.for_document_id.unwrap_or_else(str::ulid);
        let own =
            tenancy::within_for_worker(company, async |tx| Folder::of(tx, company).await).await?;
        // Object before row (D-075): the receipt exists only once the file
        // is stored, and the Version cannot be recorded without it.
        // Only a PDF can be asked whether it is signed (W2.11, D-159).
        let mut marks = Marks {
            digitally_signed: (mime_type == PDF).then(|| signature.found()),
            signature: None,
            unchecked,
        };
        // One nobody could look into is not judged either (W14.9, D-227).
        if marks.digitally_signed == Some(true) {
            marks.signature = Some(signatures::State::Unclear);
            if unchecked.is_none() {
                let said = folder.path().join("signatures");
                tokio::fs::create_dir(&said).await?;
                match signatures::state(&tools, &copy, &said).await {
                    Ok(state) => marks.signature = Some(state),
                    Err(error) => {
                        wait(attempt, &error);
                        return Ok(());
                    }
                }
            }
        }
        // The same content is stored once in a company (W3.8, D-070).
        let again = tenancy::within_for_worker(company, async |tx| {
            duplicates::stored_already(tx, &storage, (&sha256, size), mime_type, marks).await
        })
        .await?;
        let (stored, new) = match again {
            Some(stored) => (stored, false),
            None => {
                let to = (&own, document);
                let stored = storage
                    .put_original(to, &copy, sha256.clone(), size, mime_type, marks)
                    .await?;
                (stored, true)
            }
        };

        let version = tenancy::within_for_worker(company, async |tx| {
            // The Document first, as everything that changes one holds it.
            let refused = match upload.for_document_id {
                Some(document) => access::cannot_add_version(tx, upload.user_id, document).await?,
                None => None,
            };
            let waiting = waits(tx, upload.id).await?;
            if !waiting || refused.is_some() {
                if let (true, Some(reason)) = (waiting, refused) {
                    reject(tx, company, &upload, Some(&sha256), reason).await?;
                }
                if new {
                    duplicates::spare(company, &stored).await?;
                }
                return Ok(None);
            }
            let stored = if new {
                duplicates::store_once(tx, &storage, company, stored).await?
            } else {
                stored
            };

            // The file of a template has the name someone gave the Document,
            // and its ending is ours.
            let title = match making {
                Some(_) => upload
                    .filename
                    .strip_suffix(".docx")
                    .unwrap_or(&upload.filename),
                None => &upload.filename,
            };
            if upload.for_document_id.is_none() {
                new_document(tx, company, document, &upload, title).await?;
            }
            let version = versions::add(
                tx,
                company,
                document,
                &stored,
                &upload.filename,
                Some(upload.user_id),
                upload.capture().as_ref(),
            )
            .await?;
            storage.still_there(&stored).await?;
            reading::wait(tx, company, version.id, stored.media_type()).await?;
            db::query!(
                tx,
                "UPDATE uploads SET status = 'clean', sha256 = {sha256}, size_bytes = {size}, document_id = {document}, updated_at = now()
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
                    template: making.as_ref().map(|making| making.template_id),
                    scan: cutting
                        .as_ref()
                        .and_then(|paper| Some((paper.scan_id?, paper.pages()))),
                }
            };
            // A reviewer may have split what someone else sent.
            let by = match &cutting {
                Some(paper) => Sender::Person(paper.split_by),
                None => portal::sender(tx, upload.id, upload.user_id).await?,
            };
            activity::record_sent(tx, company, by, &event).await?;
            if upload.for_document_id.is_none() {
                let from = (upload.id, upload.user_id);
                attaching::file(tx, company, from, document, title, making.as_ref()).await?;
            } else {
                duplicates::tell(tx, company, upload.user_id, document).await?;
            }
            let later = imports::brings(tx, upload.id).await?;
            Ok(Some((version.id, later, (!later).then_some(document))))
        })
        .await?;

        // Its text, for search (W4.1), and what is shown of it (W3.6). One
        // that is lost here is found at night. That of an import waits behind
        // everyone else's (W15.4).
        if let Some((version_id, later, document)) = version {
            // One that was filed as Official just now has its Facts looked for
            // (W14.14): before its text is, which then sends that.
            if let Some(document) = document
                && let Err(error) =
                    fact_proposals::read_filed(company, upload.user_id, document).await
            {
                laravel::report(error);
            }
            let read = ReadVersion {
                company_id: company,
                version_id,
                later,
            };
            if let Err(error) = read.send().await {
                laravel::report(error);
            }
            let pictures = MakePictures {
                company_id: company,
                version_id,
                again: false,
                later,
            };
            if let Err(error) = pictures.send().await {
                laravel::report(error);
            }
        }

        // Only after the records are committed: drop the quarantined copy.
        storage.drop_quarantined(&upload.storage_key).await
    }
}
