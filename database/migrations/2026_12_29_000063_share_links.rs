//! Links for people without an account (W12.1, D-248).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0104_share_links.sql"))
        .unprepared()
        .await?;

    Ok(())
}
