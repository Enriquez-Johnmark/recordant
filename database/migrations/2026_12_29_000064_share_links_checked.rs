//! The check of the migration before this one (W12.1, D-248).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0105_share_links_checked.sql"))
        .unprepared()
        .await?;

    Ok(())
}
