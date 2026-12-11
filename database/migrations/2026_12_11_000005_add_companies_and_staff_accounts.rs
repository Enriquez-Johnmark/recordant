//! Company details and status, staff accounts and the staff console's
//! database role and functions (W1.1, D-139).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0009_companies_and_staff.sql"))
        .unprepared()
        .await?;

    Ok(())
}
