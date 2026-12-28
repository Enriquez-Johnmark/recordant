//! Approval chains (W10.1, D-233).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0092_approvals.sql"))
        .unprepared()
        .await?;

    Ok(())
}
