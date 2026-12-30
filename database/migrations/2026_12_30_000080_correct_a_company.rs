//! Our staff correct a company’s name, registered name and TIN (W1.1, D-264).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0120_correct_a_company.sql"))
        .unprepared()
        .await?;

    Ok(())
}
