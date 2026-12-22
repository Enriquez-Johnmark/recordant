//! Changes to where Folders sit take turns (Q5, D-176).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0044_folder_changes_take_turns.sql"))
        .unprepared()
        .await?;

    Ok(())
}
