//! A person in several companies lands in the one they worked in last
//! (W1.5, D-146).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0013_last_used_company.sql"))
        .unprepared()
        .await?;

    Ok(())
}
