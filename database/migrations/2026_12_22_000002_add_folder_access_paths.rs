//! Why someone can open a Folder (W2.9, D-154): every way in as a row, and
//! `folder_access()` rebuilt on them.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0029_folder_access_paths.sql"))
        .unprepared()
        .await?;

    Ok(())
}
