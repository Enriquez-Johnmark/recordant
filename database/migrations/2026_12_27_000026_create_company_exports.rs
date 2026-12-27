//! The exports a company's admins make themselves (W9.6, D-212).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0067_company_exports.sql"))
        .unprepared()
        .await?;

    Ok(())
}
