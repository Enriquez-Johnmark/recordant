//! Projects, and what a company calls them (W6.2, D-164).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0039_projects.sql"))
        .unprepared()
        .await?;

    Ok(())
}
