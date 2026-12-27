//! Every permanent delete is kept outside the database too (W7.4, D-199).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0056_deletion_ledger.sql"))
        .unprepared()
        .await?;

    Ok(())
}
