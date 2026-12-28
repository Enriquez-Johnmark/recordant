//! Which Facts a Document type usually holds (W14.13, D-224).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0078_usual_facts.sql"))
        .unprepared()
        .await?;

    Ok(())
}
