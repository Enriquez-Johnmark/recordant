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
//! No screen or text calls the log tamper-evident before W5.6 (D-029).

use std::collections::BTreeSet;

use aws_sdk_s3::types::ChecksumAlgorithm;
use laravel::str::Ulid;
use serde_json::json;

use crate::chain::Kept;
use crate::storage::{Storage, s3_error};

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

/// Every digest kept of `company`'s Activity log.
///
/// # Errors
///
/// Returns the storage error, or one when something else is there: only
/// someone else can have put it there.
pub async fn of(storage: &Storage, company: Ulid) -> laravel::Result<BTreeSet<Kept>> {
    storage
        .every_digest(&format!("{company}/"))
        .await?
        .iter()
        .map(|name| {
            read(name).ok_or_else(|| {
                laravel::Error::msg(format!(
                    "{name} is among the digests and is not one of ours"
                ))
            })
        })
        .collect()
}

/// Keep how `company`'s chain is today. Twice a day does no harm.
///
/// # Errors
///
/// Returns the storage error, or one when the bucket would let someone
/// remove the digest within 10 years.
pub async fn keep(storage: &Storage, company: Ulid, now: &Kept) -> laravel::Result<()> {
    let made = laravel::now().timestamp();
    let day = made.in_tz("Asia/Manila")?.date().to_string();
    let client = storage.digests()?;
    let lock = client
        .get_object_lock_configuration()
        .bucket(&storage.digests_bucket)
        .send()
        .await
        .map_err(s3_error)?;
    let rule = lock
        .object_lock_configuration()
        .and_then(|lock| lock.rule())
        .and_then(|rule| rule.default_retention());
    let locks = rule.is_some_and(|rule| {
        rule.mode()
            .is_some_and(|mode| mode.as_str() == "COMPLIANCE")
            && (rule.years() >= Some(YEARS) || rule.days() >= Some(YEARS * 366))
    });
    if !locks {
        return Err(laravel::Error::msg(
            "the bucket for digests does not lock what is in it for 10 years",
        ));
    }
    let says = json!({
        "format": "recordant-digest-1",
        "company": company,
        "entries": now.entries,
        "fingerprint_of_the_last": now.hash,
        "made_at": made.to_string(),
    });
    client
        .put_object()
        .bucket(&storage.digests_bucket)
        .key(name(company, &day, now))
        .content_type("application/json")
        // A bucket with a lock takes nothing without a checksum.
        .checksum_algorithm(ChecksumAlgorithm::Sha256)
        .body(serde_json::to_vec(&says)?.into())
        .send()
        .await
        .map_err(s3_error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use laravel::str::Ulid;

    use super::{Kept, name, read};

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
