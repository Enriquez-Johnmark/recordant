//! A Version checks its Original file while its company is set; the Original
//! file's reference to its Version waits for the commit (W2.1, D-149).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0021_check_originals_before_commit.sql"))
        .unprepared()
        .await?;

    Ok(())
}
