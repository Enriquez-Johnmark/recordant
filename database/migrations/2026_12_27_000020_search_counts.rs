//! How search does, in counts alone (W4.7, D-205).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0061_search_counts.sql"))
        .unprepared()
        .await?;

    Ok(())
}
