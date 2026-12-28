//! Legal hold (W11.2, D-235).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0095_legal_holds.sql"))
        .unprepared()
        .await?;

    Ok(())
}
