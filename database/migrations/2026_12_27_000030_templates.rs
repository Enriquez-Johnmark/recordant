//! Making a Document from a template (W14.10, D-217).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0071_templates.sql"))
        .unprepared()
        .await?;

    Ok(())
}
