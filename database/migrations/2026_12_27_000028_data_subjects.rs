//! Data-subject tools: erasing a Contact and chosen log details (W11.4, D-215).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0069_data_subjects.sql"))
        .unprepared()
        .await?;

    Ok(())
}
