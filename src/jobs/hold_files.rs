//! Runs on the worker, which alone may (W11.2, D-235): storage is told to
//! keep every Original file of a Document on legal hold, and to let go of
//! those no hold is about any more. `held_files` says which it was told of.
//!
//! It is sent when a hold is placed or released, and every 15 minutes for a
//! company in which something was filed or added since.

use laravel::config::Section;
use laravel::db::{self, Transaction};
use laravel::queue::{Queueable, job};
use laravel::str::Ulid;

use crate::storage::Storage;
use crate::{imports, tenancy, versions};

/// How many files are looked up at once.
const AT_ONCE: i64 = 500;
/// How long one turn lasts, in seconds: then what waits goes first.
const TURN: i64 = 5 * 60;

#[derive(Queueable)]
pub struct HoldFiles {
    pub company_id: Ulid,
    /// Tell storage of every file again, as after a restore from backup or
    /// when one was put back by hand.
    pub again: bool,
    /// The file the last turn ended with; empty in the first.
    pub after: String,
}

impl HoldFiles {
    /// For `company`, what changed.
    #[must_use]
    pub const fn of(company: Ulid) -> Self {
        Self {
            company_id: company,
            again: false,
            after: String::new(),
        }
    }
}

#[job(name = "files.hold", queue = "scan", tries = 1, timeout = 30.minutes())]
impl HoldFiles {
    async fn handle(mut self, storage: Section<Storage>) -> laravel::Result<()> {
        let company = self.company_id;
        let began = laravel::now().timestamp().as_second();
        let mut failed = None;
        loop {
            let keys = tenancy::within_for_worker(company, async |tx| {
                next(tx, self.again, &self.after).await
            })
            .await?;
            if keys.is_empty() {
                // The others are done, and the next run finds this one again.
                return failed.map_or(Ok(()), Err);
            }
            for key in keys {
                if let Err(error) = settle(company, &storage, &key).await {
                    tracing::error!(%company, %key, "A file could not be held in storage, or let go");
                    failed = Some(error);
                }
                self.after = key;
            }
            if is_over(began, laravel::now().timestamp().as_second()) {
                if let Some(error) = failed {
                    laravel::report(error);
                }
                self.dispatch().on_queue(imports::LATER).await?;
                return Ok(());
            }
        }
    }
}

/// Whether the turn that began then is over now, both in seconds.
const fn is_over(began: i64, now: i64) -> bool {
    now - began > TURN
}

/// The next files of the company to tell storage of, by name.
async fn next(tx: &mut Transaction<'_>, again: bool, after: &str) -> laravel::Result<Vec<String>> {
    Ok(db::query!(
        tx,
        "WITH wanted AS MATERIALIZED (
             SELECT DISTINCT o.storage_key FROM held_documents h
             JOIN versions v ON v.company_id = h.company_id AND v.document_id = h.document_id
             JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
         )
         SELECT k.storage_key FROM (
             SELECT w.storage_key FROM wanted w
             WHERE {again} OR NOT EXISTS (SELECT 1 FROM held_files f WHERE f.storage_key = w.storage_key)
             UNION
             SELECT f.storage_key FROM held_files f
             WHERE {again} OR NOT EXISTS (SELECT 1 FROM wanted w WHERE w.storage_key = f.storage_key)
             UNION
             SELECT o.storage_key FROM original_files o WHERE {again}
         ) k
         WHERE k.storage_key > {after}
         ORDER BY k.storage_key LIMIT {AT_ONCE}"
    )
    .select_as::<(String,)>()
    .await?
    .into_iter()
    .map(|(key,)| key)
    .collect())
}

/// Tell storage of one file what the holds say now. Removing it waits
/// meanwhile, and so does recording a Version with it.
async fn settle(company: Ulid, storage: &Storage, key: &str) -> laravel::Result<()> {
    tenancy::within_for_worker(company, async |tx| {
        versions::hold_file(tx, key).await?;
        let held: Option<bool> = db::query!(
            tx,
            "SELECT EXISTS (SELECT 1 FROM original_files o
                            JOIN versions v ON v.company_id = o.company_id AND v.id = o.version_id
                            JOIN held_documents h ON h.company_id = v.company_id AND h.document_id = v.document_id
                            WHERE o.storage_key = {key})"
        )
        .scalar()
        .await?;
        let held = held == Some(true);
        storage.hold(key, held).await?;
        if held {
            db::query!(
                tx,
                "INSERT INTO held_files (company_id, storage_key) VALUES ({company}, {key}) ON CONFLICT DO NOTHING"
            )
            .insert()
            .await?;
        } else {
            db::query!(tx, "DELETE FROM held_files WHERE storage_key = {key}")
                .delete()
                .await?;
        }
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::is_over;

    #[test]
    fn a_turn_lasts_five_minutes() {
        assert!(!is_over(1_000, 1_000));
        assert!(!is_over(1_000, 1_300));
        assert!(is_over(1_000, 1_301));
    }
}
