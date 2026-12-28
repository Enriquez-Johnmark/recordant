//! Reminders (W10.2, D-229): that a Document expires, so many days before as
//! its type says, and that the day came to look at it again. They are
//! notifications (`crate::notifications`), written each morning by
//! `notifications:send --daily`.
//!
//! What was reminded of is kept in `reminders`, one row a Document and kind,
//! so that a missed morning is made up for and nobody is told twice.

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::time::civil::Date;

use crate::access;
use crate::notifications::{self, Kind};
use crate::tenancy;

/// One that is due.
#[derive(Debug, db::FromRow)]
pub(crate) struct Due {
    pub document: Ulid,
    pub kind: Kind,
    /// The day it is of.
    pub day: Date,
    pub days_before: i32,
}

/// How many Documents one transaction reminds of, so that a company's first
/// morning does not hold its records up.
const AT_ONCE: usize = 100;

/// Remind the people of `company` of what is due on `today`, and give back
/// how many Documents that were.
///
/// # Errors
///
/// Returns the database's error; what was reminded of until then stays so.
pub async fn send(company: Ulid, today: Date) -> laravel::Result<usize> {
    let mut reminded = 0;
    loop {
        let some = send_some(company, today).await?;
        reminded += some;
        if some < AT_ONCE {
            return Ok(reminded);
        }
    }
}

/// A company that is suspended, or whose contract ended, has nobody to act
/// on it.
async fn send_some(company: Ulid, today: Date) -> laravel::Result<usize> {
    tenancy::within(company, async |tx| {
        let at_work: Option<bool> = db::query!(
            tx,
            "SELECT status = 'active' AND leaving_at IS NULL AND deleted_at IS NULL
             FROM companies WHERE id = {company}"
        )
        .scalar()
        .await?;
        if at_work != Some(true) {
            return Ok(0);
        }
        let due = access::reminders_due(tx, today, AT_ONCE).await?;
        for one in &due {
            remind(tx, company, one).await?;
        }
        Ok(due.len())
    })
    .await
}

async fn remind(tx: &mut Transaction<'_>, company: Ulid, due: &Due) -> laravel::Result<()> {
    let Due {
        document,
        kind,
        day,
        days_before,
    } = due;
    let name = kind.name();
    db::query!(
        tx,
        "INSERT INTO reminders (company_id, document_id, kind, day, days_before)
         VALUES ({company}, {document}, {name}, {day}, {days_before})
         ON CONFLICT (company_id, document_id, kind)
         DO UPDATE SET day = excluded.day, days_before = excluded.days_before"
    )
    .insert()
    .await?;
    let people = access::to_remind(tx, *document).await?;
    notifications::remind(tx, company, *kind, *document, *day, &people).await
}
