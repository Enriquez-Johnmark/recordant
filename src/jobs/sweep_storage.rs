//! Runs on the worker, for one company at a time: the files in its folder of
//! the originals bucket, and of the one for Derived files (W9.5), that no row
//! names (W3.1, D-075, D-188). An upload
//! that stopped half-way leaves one, and so does a removal that failed.
//!
//! Those older than 7 days are removed, and can be brought back for 35 days.
//! More than 100 in one company is no accident of that kind: it looks like
//! rows that were lost, as after a restore of the database, so then nothing
//! is removed and we are told.

use laravel::config::Section;
use laravel::db;
use laravel::queue::{Queueable, job};
use laravel::str::Ulid;

use super::remove_files::unless_named;
use crate::storage::{Folder, Kept, Storage};
use crate::tenancy;

/// How old a file must be: longer than anything takes that stores a file
/// before its row.
const DAYS: i64 = 7;

/// The most that are removed from one company in one night.
const MOST: usize = 100;

#[derive(Queueable)]
pub struct SweepStorage {
    pub company_id: Ulid,
    /// Say what would be removed and remove nothing, as after a restore.
    pub report_only: bool,
}

#[job(name = "storage.sweep", queue = "scan", tries = 1, timeout = 30.minutes())]
impl SweepStorage {
    async fn handle(self, storage: Section<Storage>) -> laravel::Result<()> {
        let company = self.company_id;
        let folder =
            tenancy::within_for_worker(company, async |tx| Folder::of(tx, company).await).await?;
        let mut unnamed = Vec::new();
        for there in [Kept::Originals, Kept::Derived] {
            let found = no_row_names(&storage, there, company, &folder).await?;
            unnamed.extend(found.into_iter().map(|key| (there, key)));
        }
        let found = unnamed.len();
        if found == 0 {
            return Ok(());
        }
        if self.report_only {
            tracing::warn!(%company, found, first = %unnamed[0].1, "Files in storage that no Version names; nothing was removed");
            return Ok(());
        }
        if found > MOST {
            return Err(laravel::Error::msg(format!(
                "{found} files of company {company} in storage have no Version, too many to be leftovers: \
                 nothing was removed. Find out whether rows were lost."
            )));
        }
        let mut removed = Vec::new();
        for (there, key) in &unnamed {
            if tenancy::within_for_worker(company, async |tx| {
                unless_named(tx, &storage, key, async || match there {
                    Kept::Originals => storage.remove(key).await,
                    Kept::Derived => storage.drop_derived(key).await,
                })
                .await
            })
            .await?
            {
                removed.push(key);
            }
        }
        tracing::warn!(%company, removed = removed.len(), "Removed files from storage that no Version named");
        Ok(())
    }
}

/// The files in `folder`, kept `there`, that are old enough and that no row
/// names.
async fn no_row_names(
    storage: &Storage,
    there: Kept,
    company: Ulid,
    folder: &Folder,
) -> laravel::Result<Vec<String>> {
    let now = laravel::now().timestamp().as_second();
    let mut unnamed = Vec::new();
    let mut from = None;
    loop {
        let (files, next) = storage.files_in(folder, there, from).await?;
        let old: Vec<String> = files
            .into_iter()
            .filter(|file| is_old(file.since.as_second(), now))
            .map(|file| file.key)
            .collect();
        let old = serde_json::to_value(old)?;
        let found = tenancy::within_for_worker(company, async |tx| {
            db::query!(
                tx,
                "SELECT key FROM jsonb_array_elements_text({old}::jsonb) AS key
                 WHERE NOT EXISTS (SELECT 1 FROM original_files o WHERE o.storage_key = key)
                   AND NOT EXISTS (SELECT 1 FROM derived_files f WHERE f.storage_key = key)"
            )
            .select()
            .await?
            .iter()
            .map(|row| row.try_get("key"))
            .collect::<laravel::Result<Vec<String>>>()
        })
        .await?;
        unnamed.extend(found);
        from = next;
        if from.is_none() {
            return Ok(unnamed);
        }
    }
}

/// Whether a file there `since` then has been without a row for too long:
/// more than `DAYS`, in seconds.
fn is_old(since: i64, now: i64) -> bool {
    now - since > DAYS * 24 * 60 * 60
}

#[cfg(test)]
mod tests {
    use super::is_old;

    #[test]
    fn a_file_is_old_after_seven_whole_days() {
        assert!(!is_old(1000, 1000 + 604_800));
        assert!(is_old(1000, 1000 + 604_801));
    }
}
