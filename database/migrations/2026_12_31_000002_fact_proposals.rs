//! The Facts AI proposes from an Official Version (W14.14, W14.15, D-263).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0121_fact_proposals.sql"))
        .unprepared()
        .await?;

    Ok(())
}
