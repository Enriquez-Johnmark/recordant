//! The sign-in company lookup gets its own unprivileged owner, so it works on
//! managed PostgreSQL as well as under a superuser (Q5).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0003_company_lookup.sql"))
        .unprepared()
        .await?;

    Ok(())
}
