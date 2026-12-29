//! Runs on the worker every night, for one company at a time: what does not
//! stay in quarantine (W3.3, D-047, D-193).
//!
//! * An upload nobody finished within 7 days goes, with its parts.
//! * A held file that no admin decided about within 30 days is refused.
//! * The file of a refused one goes 30 days after it was refused. Its row
//!   stays, as what the Activity log's entries are about.
//!
//! The bucket removes what is older by itself (`scripts/storage_layout.py`),
//! which only matters if this fails.

use laravel::config::Section;
use laravel::db;
use laravel::queue::{Queueable, job};
use laravel::str::Ulid;

use crate::activity::{self, Event};
use crate::quarantine::{DAYS_KEPT, NOBODY_DECIDED};
use crate::storage::Storage;
use crate::{imports, portal, tenancy, unlocking};

const DAY: i64 = 24 * 60 * 60;

/// How long an upload may take, in days: as long as storage keeps its parts
/// (D-188).
const DAYS_TO_FINISH: i64 = 7;

#[derive(Queueable)]
pub struct ClearQuarantine {
    pub company_id: Ulid,
}

#[derive(db::FromRow)]
struct Old {
    id: Ulid,
    user_id: i64,
    filename: String,
    storage_key: String,
    s3_upload_id: String,
    status: String,
}

#[job(
    name = "quarantine.clear",
    queue = "scan",
    tries = 3,
    backoff = 10.minutes(),
    timeout = 30.minutes()
)]
impl ClearQuarantine {
    async fn handle(self, storage: Section<Storage>) -> laravel::Result<()> {
        let company = self.company_id;
        let now = laravel::now().timestamp().as_second();
        let (unfinished, kept) = (now - DAYS_TO_FINISH * DAY, now - DAYS_KEPT * DAY);
        let old = tenancy::within_for_worker(company, async |tx| {
            db::query!(
                tx,
                "SELECT id, user_id, filename, storage_key, s3_upload_id, status
                 FROM uploads
                 WHERE document_id IS NULL
                   AND ((status = 'uploading' AND created_at < to_timestamp({unfinished}))
                        OR (status IN ('held', 'rejected') AND cleared_at IS NULL AND updated_at < to_timestamp({kept})))
                 ORDER BY id"
            )
            .select_as::<Old>()
            .await
        })
        .await?;
        for upload in old {
            tenancy::within_for_worker(company, async |tx| {
                // As it still is: it may be finished, or let through, right
                // now. The row is changed first and held until the file is
                // gone, so a refusal by storage undoes the change.
                let changed = match upload.status.as_str() {
                    "uploading" => {
                        db::query!(
                            tx,
                            "DELETE FROM uploads WHERE id = {upload.id} AND status = 'uploading'"
                        )
                        .delete()
                        .await?
                    }
                    "held" => {
                        db::query!(
                            tx,
                            "UPDATE uploads
                             SET status = 'rejected', reject_reason = {NOBODY_DECIDED}, cleared_at = now(), updated_at = now()
                             WHERE id = {upload.id} AND status = 'held'"
                        )
                        .update()
                        .await?
                    }
                    _ => {
                        db::query!(
                            tx,
                            "UPDATE uploads SET cleared_at = now()
                             WHERE id = {upload.id} AND status = 'rejected' AND updated_at < to_timestamp({kept})"
                        )
                        .update()
                        .await?
                    }
                };
                if changed == 0 {
                    return Ok(());
                }
                if upload.status == "held" {
                    let event = Event::UploadRejected {
                        upload: upload.id,
                        filename: &upload.filename,
                        reason: NOBODY_DECIDED,
                    };
                    let by = portal::sender(tx, upload.id, upload.user_id).await?;
                    activity::record(tx, company, Some(by), &event).await?;
                }
                // Its row stays, as what the log's entries are about (D-092).
                if upload.status != "uploading" {
                    let event = Event::UploadCleared {
                        upload: upload.id,
                        filename: &upload.filename,
                    };
                    activity::record(tx, company, None, &event).await?;
                }
                if upload.status == "uploading" {
                    storage
                        .drop_parts(&upload.storage_key, &upload.s3_upload_id)
                        .await?;
                }
                storage.drop_quarantined(&upload.storage_key).await
            })
            .await?;
        }
        // Nor does the password of a file nobody tried (W14.7).
        unlocking::tidy(&storage, company).await?;
        // And imports that are over (W15.4).
        imports::tidy(company).await
    }
}
