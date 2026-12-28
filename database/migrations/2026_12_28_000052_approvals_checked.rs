//! The check of the migration before this one (W10.1, D-233).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0093_approvals_checked.sql"))
        .unprepared()
        .await?;

    Ok(())
}
