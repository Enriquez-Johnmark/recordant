//! Inside a company's transaction, users are those of that company (W1.11).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0007_users_by_company.sql"))
        .unprepared()
        .await?;

    Ok(())
}
