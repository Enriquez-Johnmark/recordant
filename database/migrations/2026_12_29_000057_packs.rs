//! Industry packs (W13.1, D-238).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0098_packs.sql"))
        .unprepared()
        .await?;

    Ok(())
}
