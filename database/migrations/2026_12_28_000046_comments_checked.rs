//! The checks of the migration before (W10.6, D-230).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0087_comments_checked.sql"))
        .unprepared()
        .await?;

    Ok(())
}
