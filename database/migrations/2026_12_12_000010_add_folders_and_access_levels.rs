//! Folders and access levels (W2.7, D-151): Folders, grants, the access
//! check, a General Folder for every company, and the spike's typed Folder
//! names moved to real Folders.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0022_folders_and_access.sql"))
        .unprepared()
        .await?;

    Ok(())
}
