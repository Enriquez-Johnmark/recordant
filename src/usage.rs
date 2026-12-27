//! What a company uses (W7.2, D-097, D-207): the space of its files and the
//! pages we read from scans, for its admins; our staff see the same in the
//! console. Nothing is limited by it, and it says no price.
//!
//! The numbers are of the whole company, Confidential folders too: an admin
//! learns how much there is in all, and nothing of where or what.

use laravel::db;
use laravel::str::Ulid;
use serde::Serialize;

use crate::reading::{self, Month};
use crate::tenancy;

/// How many months of pages are shown, this one included.
pub const MONTHS: i32 = 12;

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Usage {
    /// What its Original files take, also those in Trash. A file two
    /// Versions share counts once, as it is stored once (D-194).
    pub stored_bytes: i64,
    /// Files whose text still waits to be read (W4.3).
    pub waiting: i64,
    pub months: Vec<Month>,
}

/// # Errors
///
/// Returns the database's error.
pub async fn of(company: Ulid) -> laravel::Result<Usage> {
    tenancy::within(company, async |tx| {
        let stored: Option<i64> = db::query!(
            tx,
            "SELECT coalesce(sum(size_bytes), 0)::bigint
             FROM (SELECT DISTINCT storage_key, size_bytes FROM original_files WHERE company_id = {company}) f"
        )
        .scalar()
        .await?;
        Ok(Usage {
            stored_bytes: stored.unwrap_or(0),
            waiting: reading::waiting(tx).await?,
            months: reading::months(tx, MONTHS).await?,
        })
    })
    .await
}
