//! Trash for Documents and single Versions, and the two functions that
//! delete what is in it permanently (W2.10, D-155).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0030_trash.sql"))
        .unprepared()
        .await?;

    Ok(())
}
