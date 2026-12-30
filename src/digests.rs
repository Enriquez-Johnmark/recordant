//! The daily digest of each company's Activity log, kept where nobody can
//! change or remove it (W5.2, D-061, D-197; ADR 0004).
//!
//! The hash chain (`src/chain.rs`) shows any change by someone who cannot
//! also rewrite every link after it. Someone with full access to the database
//! can. So every night the fingerprint of the chain's last entry goes to a
//! bucket whose lock not even we can lift for 10 years, and the whole chain
//! is compared with every fingerprint kept there.
//!
//! A digest says how many entries there were and the last one's
//! fingerprint: no name, and nothing an entry says. Its own name in storage
//! says all of it, so that listing the bucket is enough. What someone
//! deleted there is listed too: a delete in a locked bucket only puts a mark
//! on top.
//!
//! After a restore from backup the entries since that backup are gone, and
//! the digests of them stay. For each, `restore:finish` puts another object
//! beside it that says so (W7.4, D-199), and only then does the check expect
//! those entries no longer. Someone who changes the database alone cannot
//! add one, and each stays to be seen for as long as a digest.
//!
//! An authority that is not us puts a time-stamp on each digest, which is
//! kept beside it (`src/stamps.rs`, W11.6, D-226), and once a week the
//! company's admins get the fingerprint by email, so that they hold one that
//! never was ours to change.
//!
//! No screen or text calls the log tamper-evident before W5.6 (D-029).

use std::collections::BTreeSet;

use aws_sdk_s3::Client;
use aws_sdk_s3::types::{ChecksumAlgorithm, DefaultRetention, ObjectLockRetentionMode};
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::time::civil::Date;
use laravel::{db, mail};
use serde_json::json;

use crate::chain::Kept;
use crate::mail::{LogFingerprint, manila};
use crate::storage::{Storage, s3_error};
use crate::{confidential, stamps, tenancy};

/// How long the bucket must keep a digest (D-062).
const YEARS: i32 = 10;

/// Names start with a company's id, not with its folder in storage: that one
/// is in the database, where someone could change it to hide the digests.
fn name(company: Ulid, day: &str, kept: &Kept) -> String {
    format!("{company}/{day}/{}-{}.json", kept.entries, kept.hash)
}

/// What a digest's name says; none for a name we never gave.
fn read(name: &str) -> Option<Kept> {
    let (entries, hash) = name
        .strip_suffix(".json")?
        .rsplit_once('/')?
        .1
        .split_once('-')?;
    let entries = entries.parse().ok().filter(|entries| *entries > 0)?;
    let is_hash = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
    is_hash.then(|| Kept {
        entries,
        hash: hash.to_owned(),
    })
}

/// The name of what says that the entries of `lost` went with a restore.
fn name_of_lost(company: Ulid, day: &str, lost: &Kept) -> String {
    format!("{company}/{day}/{LOST}{}-{}.json", lost.entries, lost.hash)
}

const LOST: &str = "lost-";

/// The name of the time-stamp on the digest called `name`.
fn name_of_stamp(name: &str) -> String {
    format!("{}{STAMP}", name.trim_end_matches(".json"))
}

const STAMP: &str = ".tsr";

/// The digests of a company's Activity log.
#[derive(Debug, Default)]
pub struct Digests {
    /// What the log must still be like.
    pub kept: BTreeSet<Kept>,
    /// Those of entries that went with a restore from backup.
    pub lost: BTreeSet<Kept>,
    /// The names of all that is there.
    names: BTreeSet<String>,
}

impl Digests {
    /// How many entries the log had when the last digest before `day` was
    /// kept, those that went with a restore left out.
    #[must_use]
    pub fn before(&self, company: Ulid, day: Date) -> i64 {
        self.names
            .range(..format!("{company}/{day}/"))
            .filter_map(|name| read(name))
            .filter(|kept| self.kept.contains(kept))
            .map(|kept| kept.entries)
            .max()
            .unwrap_or(0)
    }
}

/// Every digest kept of `company`'s Activity log.
///
/// # Errors
///
/// Returns the storage error, or one when something else is there: only
/// someone else can have put it there.
pub async fn of(storage: &Storage, company: Ulid) -> laravel::Result<Digests> {
    let mut digests = Digests {
        names: storage.every_digest(&format!("{company}/")).await?,
        ..Digests::default()
    };
    for name in &digests.names {
        let of = name.replace(STAMP, ".json");
        if of != *name && digests.names.contains(&of) {
            continue;
        }
        let digest = name.replacen(&format!("/{LOST}"), "/", 1);
        let kept = read(&digest).ok_or_else(|| {
            laravel::Error::msg(format!(
                "{name} is among the digests and is not one of ours"
            ))
        })?;
        if digest == *name {
            digests.kept.insert(kept);
        } else {
            digests.lost.insert(kept);
        }
    }
    digests.kept = &digests.kept - &digests.lost;
    Ok(digests)
}

/// What came of keeping a digest.
#[derive(Clone, Copy, Debug)]
pub struct Keeping {
    /// No digest of this week was there yet. A week begins on Monday.
    pub first_of_the_week: bool,
    /// It has a time-stamp.
    pub stamped: bool,
}

/// Keep how `company`'s chain is today, with a time-stamp of the authority
/// at `stamps_at`. Twice a day does no harm: what is there with all of it
/// stays as it is, and one without its time-stamp is kept again with it.
///
/// One the authority gives no time-stamp is kept all the same. The next
/// night's covers its entries too, for they are in the same chain.
///
/// # Errors
///
/// Returns the storage error, or one when the bucket would let someone
/// remove the digest within 10 years.
pub async fn keep(
    storage: &Storage,
    stamps_at: Option<&str>,
    company: Ulid,
    (before, now): (&Digests, &Kept),
) -> laravel::Result<Keeping> {
    let made = laravel::now().timestamp();
    let today = made.in_tz("Asia/Manila")?.date();
    let monday = today.checked_sub(i64::from(today.weekday().to_monday_zero_offset()).days())?;
    let first_of_the_week = before
        .names
        .range(format!("{company}/{monday}")..)
        .next()
        .is_none();

    let name = name(company, &today.to_string(), now);
    let is_there = |name: &str| before.names.contains(name);
    let stamped = is_there(&name_of_stamp(&name));
    if is_there(&name) && (stamped || stamps_at.is_none()) {
        return Ok(Keeping {
            first_of_the_week,
            stamped,
        });
    }
    let says = says(company, now, "recordant-digest-1")?;
    let stamp = match stamps_at {
        None => None,
        Some(url) => stamps::ask(url, &says).await.map_err(laravel::report).ok(),
    };
    // With the stamp or not at all, when one without it is there already.
    if stamp.is_some() || !is_there(&name) {
        put(storage, &name, says).await?;
    }
    let stamped = stamp.is_some();
    if let Some(stamp) = stamp {
        put(storage, &name_of_stamp(&name), stamp.as_bytes().to_vec()).await?;
    }
    Ok(Keeping {
        first_of_the_week,
        stamped,
    })
}

/// Send what `kept` says to the admins of `company`, unless they turned that
/// off (W11.6). It names nobody and says nothing of what an entry says, for
/// an inbox is not ours.
///
/// # Errors
///
/// Returns the database's or the queue's error.
pub async fn tell(company: Ulid, kept: &Kept, stamped: bool) -> laravel::Result<()> {
    let (name, admins) = tenancy::within(company, async |tx| {
        let name: Option<String> = db::query!(
            tx,
            "SELECT name FROM companies WHERE id = {company} AND fingerprint_emails"
        )
        .scalar()
        .await?;
        let admins = match name {
            Some(_) => confidential::admins(tx).await?,
            None => Vec::new(),
        };
        Ok((name.unwrap_or_default(), admins))
    })
    .await?;
    for person in admins {
        let email = LogFingerprint {
            name: person.name.clone(),
            company: name.clone(),
            entries: kept.entries,
            fingerprint: in_groups(&kept.hash),
            at: manila(laravel::now().timestamp().as_second()),
            stamped,
            url: format!("{}/company-settings", laravel::config().app.url),
        };
        mail::to((person.email.as_str(), person.name.as_str()))
            .queue(email)
            .await?;
    }
    Ok(())
}

/// A fingerprint as someone reads it, eight characters at a time.
fn in_groups(hash: &str) -> String {
    hash.as_bytes()
        .chunks(8)
        .map(String::from_utf8_lossy)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Say that the entries of `digest` went with a restore from backup.
///
/// # Errors
///
/// As [`keep`].
pub async fn lose(storage: &Storage, company: Ulid, digest: &Kept) -> laravel::Result<()> {
    let day = laravel::now().timestamp().in_tz("Asia/Manila")?.date();
    let name = name_of_lost(company, &day.to_string(), digest);
    let says = says(company, digest, "recordant-digest-lost-1")?;
    put(storage, &name, says).await
}

/// What a digest says.
fn says(company: Ulid, digest: &Kept, format: &str) -> laravel::Result<Vec<u8>> {
    Ok(serde_json::to_vec(&json!({
        "format": format,
        "company": company,
        "entries": digest.entries,
        "fingerprint_of_the_last": digest.hash,
        "made_at": laravel::now().timestamp().to_string(),
    }))?)
}

async fn put(storage: &Storage, name: &str, body: Vec<u8>) -> laravel::Result<()> {
    let client = storage.digests()?;
    if !locks(&client, &storage.digests_bucket).await? {
        return Err(laravel::Error::msg(
            "the bucket for digests does not lock what is in it for 10 years",
        ));
    }
    let kind = if name.ends_with(STAMP) {
        "application/timestamp-reply"
    } else {
        "application/json"
    };
    client
        .put_object()
        .bucket(&storage.digests_bucket)
        .key(name)
        .content_type(kind)
        // A bucket with a lock takes nothing without a checksum.
        .checksum_algorithm(ChecksumAlgorithm::Sha256)
        .body(body.into())
        .send()
        .await
        .map_err(s3_error)?;
    Ok(())
}

/// Whether nobody can remove from `bucket` for 10 years what is put there.
async fn locks(client: &Client, bucket: &str) -> laravel::Result<bool> {
    let lock = client
        .get_object_lock_configuration()
        .bucket(bucket)
        .send()
        .await
        .map_err(s3_error)?;
    let rule = lock
        .object_lock_configuration()
        .and_then(|lock| lock.rule())
        .and_then(|rule| rule.default_retention());
    Ok(rule.is_some_and(for_years))
}

/// Not `GOVERNANCE`, which some may lift.
fn for_years(rule: &DefaultRetention) -> bool {
    rule.mode() == Some(&ObjectLockRetentionMode::Compliance)
        && (rule.years() >= Some(YEARS) || rule.days() >= Some(YEARS * 366))
}

#[cfg(test)]
mod tests {
    use laravel::str::Ulid;

    use super::ObjectLockRetentionMode::{Compliance, Governance};
    use super::{DefaultRetention, Kept, for_years, name, read};

    #[test]
    fn only_a_lock_of_ten_years_that_nobody_lifts_will_do() {
        let rule = |mode, years, days| {
            let rule = DefaultRetention::builder().mode(mode);
            for_years(&rule.set_years(years).set_days(days).build())
        };
        assert!(rule(Compliance, Some(10), None));
        assert!(rule(Compliance, None, Some(3660)));
        assert!(!rule(Compliance, Some(9), None));
        assert!(!rule(Compliance, None, Some(3659)));
        assert!(!rule(Compliance, None, None));
        assert!(!rule(Governance, Some(10), None));
    }

    #[test]
    fn a_digests_name_says_all_of_it() {
        let kept = Kept {
            entries: 1204,
            hash: "0123456789abcdef".repeat(4),
        };
        let name = name(Ulid::from_parts(1, 2), "2026-12-27", &kept);
        assert_eq!(read(&name).as_ref(), Some(&kept));
        for other in [
            name.replace(".json", ""),
            name.replace("1204", "0"),
            name.replace("1204", "many"),
            name.replace("0123", "z123"),
            name.replace("0123", "123"),
            "notes.json".to_owned(),
        ] {
            assert_eq!(read(&other), None, "{other}");
        }
    }
}
