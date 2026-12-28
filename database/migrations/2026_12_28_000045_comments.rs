//! Comments and mentions (W10.6, D-230).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0086_comments.sql"))
        .unprepared()
        .await?;

    Ok(())
}
