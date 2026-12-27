//! The words of a Folder's name are kept (W11.4, D-215).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0072_folder_words.sql"))
        .unprepared()
        .await?;

    Ok(())
}
