//! Someone with only the client portal of a company belongs to it too
//! (D-261).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0116_accounts_elsewhere.sql"))
        .unprepared()
        .await?;

    Ok(())
}
