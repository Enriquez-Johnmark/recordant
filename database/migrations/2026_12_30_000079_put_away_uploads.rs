//! A file that was not accepted can be put away (W3.7).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(include_str!("../sql/0119_put_away_uploads.sql"))
        .unprepared()
        .await?;

    Ok(())
}
