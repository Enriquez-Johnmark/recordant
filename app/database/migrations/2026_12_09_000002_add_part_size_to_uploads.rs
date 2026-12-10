use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE uploads
             ADD COLUMN part_size bigint NOT NULL DEFAULT 8388608 CHECK (part_size >= 5242880),
             ADD COLUMN reject_reason text",
    )
    .statement()
    .await?;

    Ok(())
}
