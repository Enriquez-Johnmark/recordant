//! How our servers are (W7.6, D-208): how full their disks are, how far their
//! clocks are off, and whether their queues are worked on. Each server
//! writes down its own every five minutes; `src/alerts.rs` tells us what is
//! wrong, and an outside monitor asks [`healthy`], because a server that is
//! down cannot send an email about it.

use std::path::Path;

use laravel::db;

/// From when on a disk is nearly full, in percent, and when that is over: a
/// disk that hovers around one number would send an email every few minutes.
pub const DISK_FULL: i64 = 85;
pub const DISK_FINE: i64 = 80;

/// How far a clock may be off, in milliseconds (W1.12).
pub const CLOCK_OFF: i64 = 1000;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;

/// How long an email may wait to be sent.
const MAIL_WAIT: i64 = 15 * MINUTE;

/// How long anything else may wait. A night's checks of stored files are
/// long, and a file that waits is another alert, after 15 minutes. What is
/// in `read-later` (D-203), `scan-later` (D-220) or `pictures-later` (D-192)
/// may wait for days.
const LONGEST_WAIT: i64 = 6 * HOUR;

/// How long a job that failed for good is news.
const FAILED: i64 = 24 * HOUR;

/// How old the web server's report may be: it writes one every five minutes.
const LONGEST_SILENCE: i64 = 15 * MINUTE;

/// One of our servers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Server {
    Web,
    Worker,
}

impl Server {
    const fn name(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::Worker => "worker",
        }
    }
}

/// Write down how this server is. Its clock is compared with the database's,
/// which the provider keeps right.
///
/// # Errors
///
/// Returns the disk's or the database's error.
pub async fn report(server: Server) -> laravel::Result<()> {
    // Where the app writes, and where files wait while a tool reads them.
    let waiting = tempfile::env::temp_dir();
    let disk = disk_used(Path::new("."))?.max(disk_used(&waiting)?);
    let asked = clock();
    let database: Option<i64> =
        db::query!("SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint")
            .scalar()
            .await?;
    let off = apart(asked, database.unwrap_or(asked), clock());
    let (server, now) = (server.name(), laravel::now().timestamp().as_second());
    db::query!(
        "INSERT INTO server_reports (server, disk_used, clock_off, reported_at)
         VALUES ({server}, {disk}, {off}, to_timestamp({now}))
         ON CONFLICT (server) DO UPDATE
         SET disk_used = excluded.disk_used, clock_off = excluded.clock_off, reported_at = excluded.reported_at"
    )
    .insert()
    .await?;
    Ok(())
}

/// How much of a disk is used, in percent of what the app may use.
fn disk_used(path: &Path) -> laravel::Result<i64> {
    let disk = rustix::fs::statvfs(path)?;
    Ok(percent(
        disk.f_blocks.saturating_sub(disk.f_bfree),
        disk.f_bavail,
    ))
}

/// `used` of all there is, rounded up, so that only a disk with nothing on it
/// is at 0 and one with nothing left is at 100.
fn percent(used: u64, free: u64) -> i64 {
    let all = u128::from(used) + u128::from(free);
    if all == 0 {
        return 100;
    }
    i64::try_from((u128::from(used) * 100).div_ceil(all)).unwrap_or(100)
}

/// This server's clock, in milliseconds.
fn clock() -> i64 {
    laravel::now().timestamp().as_millisecond()
}

/// How far `theirs`, read between `asked` and `answered`, is at least from
/// our clock: a slow answer is not a wrong clock.
fn apart(asked: i64, theirs: i64, answered: i64) -> i64 {
    (asked - theirs).max(theirs - answered).max(0)
}

/// What is wrong with the servers and their queues.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Trouble {
    pub mail_waits: bool,
    pub queue_waits: bool,
    pub job_failed: bool,
    pub disk_full: bool,
    pub clock_off: bool,
}

/// # Errors
///
/// Returns the database's error.
pub async fn trouble() -> laravel::Result<Trouble> {
    let now = laravel::now().timestamp().as_second();
    let (mail, other, failed) = (now - MAIL_WAIT, now - LONGEST_WAIT, now - FAILED);
    let row = db::query!(
        "SELECT EXISTS (SELECT 1 FROM jobs
                        WHERE queue = 'mail' AND available_at < to_timestamp({mail})
                          AND (reserved_at IS NULL OR reserved_at < to_timestamp({mail}))) AS mail_waits,
                EXISTS (SELECT 1 FROM jobs
                        WHERE queue NOT IN ('mail', 'read-later', 'scan-later', 'pictures-later') AND available_at < to_timestamp({other})
                          AND (reserved_at IS NULL OR reserved_at < to_timestamp({other}))) AS queue_waits,
                EXISTS (SELECT 1 FROM failed_jobs WHERE failed_at > to_timestamp({failed})) AS job_failed,
                EXISTS (SELECT 1 FROM server_reports
                        WHERE disk_used >= CASE WHEN EXISTS (SELECT 1 FROM alerts WHERE kind = 'disk_full')
                                                THEN {DISK_FINE} ELSE {DISK_FULL} END) AS disk_full,
                EXISTS (SELECT 1 FROM server_reports WHERE clock_off > {CLOCK_OFF}) AS clock_off"
    )
    .select_one()
    .await?;
    let Some(row) = row else {
        return Ok(Trouble::default());
    };
    Ok(Trouble {
        mail_waits: row.try_get("mail_waits")?,
        queue_waits: row.try_get("queue_waits")?,
        job_failed: row.try_get("job_failed")?,
        disk_full: row.try_get("disk_full")?,
        clock_off: row.try_get("clock_off")?,
    })
}

/// Whether Recordant works and can tell us when something is wrong: the
/// database answers, the scheduler runs and emails go out. Everything else
/// comes by email.
///
/// # Errors
///
/// Returns the database's error.
pub async fn healthy() -> laravel::Result<bool> {
    Ok(!is_silent().await? && !trouble().await?.mail_waits)
}

/// Whether the web server said nothing for too long, as when its scheduler
/// stopped: then no alert comes either, and what lasts is old news.
///
/// # Errors
///
/// Returns the database's error.
pub async fn is_silent() -> laravel::Result<bool> {
    let since = laravel::now().timestamp().as_second() - LONGEST_SILENCE;
    let runs: Option<bool> = db::query!(
        "SELECT EXISTS (SELECT 1 FROM server_reports
                        WHERE server = 'web' AND reported_at >= to_timestamp({since}))"
    )
    .scalar()
    .await?;
    Ok(runs != Some(true))
}

/// What a server last wrote down, for whoever looks after it.
#[derive(Debug, PartialEq, Eq)]
pub struct Report {
    pub server: String,
    pub disk_used: i64,
    pub clock_off: i64,
    pub reported_at: i64,
}

/// # Errors
///
/// Returns the database's error.
pub async fn reports() -> laravel::Result<Vec<Report>> {
    db::query!(
        "SELECT server, disk_used, clock_off, extract(epoch FROM reported_at)::bigint AS reported_at
         FROM server_reports ORDER BY server"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        Ok(Report {
            server: row.try_get("server")?,
            disk_used: row.try_get("disk_used")?,
            clock_off: row.try_get("clock_off")?,
            reported_at: row.try_get("reported_at")?,
        })
    })
    .collect()
}

/// A queue, how many jobs are due in it, and since when the oldest is.
///
/// # Errors
///
/// Returns the database's error.
pub async fn queues() -> laravel::Result<Vec<(String, i64, i64)>> {
    let now = laravel::now().timestamp().as_second();
    db::query!(
        "SELECT queue, count(*) AS due, extract(epoch FROM min(available_at))::bigint AS since
         FROM jobs WHERE available_at <= to_timestamp({now}) GROUP BY queue ORDER BY queue"
    )
    .select()
    .await?
    .iter()
    .map(|row| {
        Ok((
            row.try_get("queue")?,
            row.try_get("due")?,
            row.try_get("since")?,
        ))
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::{apart, percent};

    #[test]
    fn a_disk_is_as_full_as_the_app_finds_it() {
        assert_eq!(percent(0, 100), 0);
        assert_eq!(percent(1, 999), 1);
        assert_eq!(percent(84, 16), 84);
        assert_eq!(percent(8401, 1599), 85);
        assert_eq!(percent(50, 0), 100);
        assert_eq!(percent(0, 0), 100);
        assert_eq!(percent(u64::MAX, u64::MAX), 50);
    }

    #[test]
    fn a_slow_answer_is_not_a_wrong_clock() {
        assert_eq!(apart(1000, 1000, 1000), 0);
        assert_eq!(apart(1000, 4000, 9000), 0);
        assert_eq!(apart(1000, 9000, 9000), 0);
        assert_eq!(apart(1000, 9001, 9000), 1);
        assert_eq!(apart(1000, 999, 9000), 1);
        assert_eq!(apart(5000, 1000, 5010), 4000);
    }
}
