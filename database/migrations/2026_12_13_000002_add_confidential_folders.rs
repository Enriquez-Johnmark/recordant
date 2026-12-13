//! Confidential folders (W2.8, D-152): the Confidential mark, whether each
//! Folder is Confidential, and admins' Manage stopping at them.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0024_confidential_folders.sql"))
        .unprepared()
        .await?;

    Ok(())
}
