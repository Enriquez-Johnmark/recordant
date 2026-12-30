//! `restore:check`: is a restored copy of the database whole (W7.5, D-255)?
//! It changes nothing in it, and writes down in the real one what it found.
//!
//! Every month `infrastructure/server/restore-check.py` runs these commands
//! on the web server, for the copies AWS restores then. In a drill or before
//! a real restore is opened, a person runs the first one
//! (`docs/planning/RESTORE-PROCEDURE.md`).

use laravel::config::Section;
use laravel::config::database::{ConnectionConfig, Source};
use laravel::console::{Console, command};
use laravel::container::Inject;
use laravel::db::{self, DatabaseManager};
use laravel::http::client::reqwest::Url;

use super::activity_chain::many;
use crate::alerts::{self, Alerts};
use crate::mail::manila;
use crate::restore_checks::{self, Age, Of};
use crate::storage::Storage;

/// What the connection to the restored copy is called.
const COPY: &str = "restored-copy";

/// Files looked at of each company.
const OF_EACH: i64 = 5;

/// Check that a restored copy of the database is whole, and write down whether it is.
#[command("restore:check")]
pub async fn check(
    /// Where the copy is: its address, and after a slash its name when that is another than the real one's.
    copy: String,
    /// AWS's number for the restore, when it made the copy for a monthly check.
    #[arg(long)]
    job: Option<String>,
    /// It is of a moment someone chose, and may be older than the newest copy should be.
    #[arg(long)]
    any_age: bool,
    storage: Section<Storage>,
    to: Section<Alerts>,
    databases: Inject<DatabaseManager>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let real = laravel::config();
    let real = &real.database;
    let Some(address) =
        real.connections
            .get(&real.default)
            .and_then(|connection| match &connection.source {
                Source::Url(url) => beside(url, &copy),
                _ => None,
            })
    else {
        console.error(
            "Give the address of the restored copy, such as copy.example.com. It cannot be the real database.",
        );
        return Ok(1);
    };
    // Without the digests a log that was cut off would pass.
    storage.digests()?;
    let companies = restore_checks::companies().await?;
    let age = if any_age { Age::Any } else { Age::Newest };
    databases.add_connection(COPY, ConnectionConfig::new(address).max_connections(2));
    let looked = db::using_connection(COPY, restore_checks::look(&storage, &companies, age)).await;
    databases.remove_connection(COPY);

    let whole = match looked {
        Ok(found) => {
            if let Some(from) = found.from {
                console.line(format!("The copy is from {}.", manila(from.as_second())));
            }
            console.line(format!(
                "{} and {} of their Activity logs are as they were.",
                many(found.companies, "company", "companies"),
                many(found.entries, "entry", "entries")
            ));
            for wrong in &found.wrong {
                console.error(wrong);
            }
            found.wrong.is_empty()
        }
        Err(error) => {
            console.error(format!("The check did not finish: {error:#}."));
            laravel::report(error);
            false
        }
    };
    restore_checks::note(Of::Database, whole, job.as_deref()).await?;
    alerts::look_at_restores(&to.to).await?;
    if whole {
        console.success("The copy is whole.");
    } else {
        console.error("The copy is NOT whole.");
    }
    Ok(u8::from(!whole))
}

/// The real database's address with the copy's in its place; none when they
/// are the same, for a check of the real one would say nothing of a backup.
fn beside(real: &str, copy: &str) -> Option<String> {
    let (host, name) = copy.split_once('/').unwrap_or((copy, ""));
    let mut url = Url::parse(real).ok()?;
    let was = url.clone();
    let (host, port) = match host.rsplit_once(':') {
        Some((host, port)) => (host, Some(port.parse().ok()?)),
        None => (host, url.port()),
    };
    if host.is_empty() {
        return None;
    }
    url.set_host(Some(host)).ok()?;
    url.set_port(port).ok()?;
    if !name.is_empty() {
        url.set_path(name);
    }
    (url != was).then(|| url.to_string())
}

/// Say which Original files to look for in a restored copy of them, with the SHA-256 of each.
#[command("restore:sample")]
pub async fn sample(console: &mut Console) -> laravel::Result<u8> {
    for file in restore_checks::sample(OF_EACH).await? {
        console.line(format!("{}  {}", file.sha256, file.storage_key));
    }
    Ok(0)
}

/// Write down whether a restore that this app cannot look at itself was whole.
#[command("restore:note")]
pub async fn note(
    /// What was restored: database or files.
    of: String,
    /// Whether it was: whole or failed.
    how: String,
    /// AWS's number for the restore.
    #[arg(long)]
    job: Option<String>,
    to: Section<Alerts>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let of = Of::ALL.into_iter().find(|one| one.name() == of);
    let whole = match how.as_str() {
        "whole" => Some(true),
        "failed" => Some(false),
        _ => None,
    };
    let (Some(of), Some(whole)) = (of, whole) else {
        console.error("Say `database` or `files`, and then `whole` or `failed`.");
        return Ok(1);
    };
    restore_checks::note(of, whole, job.as_deref()).await?;
    alerts::look_at_restores(&to.to).await?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::beside;

    #[test]
    fn a_copy_is_reached_as_the_real_one_is() {
        let real = "postgres://app:se%40cret@db.example.com:5432/recordant?sslmode=verify-full&sslrootcert=/a";
        for (copy, found) in [
            ("copy.example.com", Some("copy.example.com:5432/recordant")),
            (
                "copy.example.com:5433",
                Some("copy.example.com:5433/recordant"),
            ),
            (
                "db.example.com/restored",
                Some("db.example.com:5432/restored"),
            ),
            ("db.example.com", None),
            ("db.example.com:5432/recordant", None),
            ("copy.example.com:x", None),
            ("", None),
            ("/restored", None),
        ] {
            let found = found.map(|at| {
                format!("postgres://app:se%40cret@{at}?sslmode=verify-full&sslrootcert=/a")
            });
            assert_eq!(beside(real, copy), found, "{copy}");
        }
        assert_eq!(beside("not an address", "copy.example.com"), None);
    }
}
