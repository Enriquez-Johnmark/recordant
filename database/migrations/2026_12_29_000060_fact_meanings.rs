//! What Facts mean, to be searched by (W14.18, D-246).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0101_fact_meanings.sql"))
        .unprepared()
        .await?;

    Ok(())
}
