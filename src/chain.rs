//! Checking the Activity log's hash chain (W5.1, D-161; ADR 0004).
//!
//! The database gives every entry a link in its company's chain as the
//! transaction that writes it ends (database/sql/0035_hash_chain.sql): the
//! SHA-256 of the whole entry and of the link before it. [`check`] works
//! every fingerprint out again here, from the rows alone and without the
//! database's own function, and stops at the first that does not fit.
//!
//! What it proves: since an entry was linked, nobody changed it, removed it
//! from among the others or slipped one in. Someone with full access to the
//! database could still rewrite the whole chain, or cut off its newest
//! entries: that shows against the digests kept outside it (W5.2,
//! `src/digests.rs`), which [`check`] is given. An
//! erased payload (D-061) is counted, not broken. Nothing in the product
//! calls the log tamper-evident before W5.6 (D-029).

use std::collections::{BTreeSet, HashMap};

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::tenancy;

/// How many links are read at a time.
const BATCH: i64 = 1000;

/// The first field of every link's text: how the rest is put together.
const FORMAT: &str = "recordant-chain-1";

/// Why a link does not fit: a fixed list, for the operator and our Security
/// log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Break {
    /// The chain skips a number.
    LinkMissing,
    /// The entry or its link is not what was fingerprinted.
    Changed,
    /// The link names another one before it than the one that is there.
    OutOfPlace,
    /// The link names another one before it about the same Document.
    DocumentOutOfPlace,
    /// The link is there and its entry is not.
    EntryMissing,
    /// The payload is not what was fingerprinted.
    PayloadChanged,
    /// The payload is gone, and not by an erasure, which leaves it blank.
    PayloadMissing,
    /// There is a payload the entry was written without.
    PayloadAdded,
    /// The entry is there and has no link.
    NotLinked,
    /// Its fingerprint is not the one kept outside the database (W5.2).
    NotAsKept,
    /// Entries that were there when a digest was kept are gone (W5.2).
    CutOff,
}

impl Break {
    /// The stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::LinkMissing => "link_missing",
            Self::Changed => "changed",
            Self::OutOfPlace => "out_of_place",
            Self::DocumentOutOfPlace => "document_out_of_place",
            Self::EntryMissing => "entry_missing",
            Self::PayloadChanged => "payload_changed",
            Self::PayloadMissing => "payload_missing",
            Self::PayloadAdded => "payload_added",
            Self::NotLinked => "not_linked",
            Self::NotAsKept => "not_as_kept",
            Self::CutOff => "cut_off",
        }
    }

    /// What the operator reads.
    #[must_use]
    pub const fn sentence(self) -> &'static str {
        match self {
            Self::LinkMissing => "its link is missing from the chain",
            Self::Changed => "it was changed after it was written",
            Self::OutOfPlace => "it does not follow the entry before it",
            Self::DocumentOutOfPlace => {
                "it does not follow the entry before it about the same Document"
            }
            Self::EntryMissing => "it was removed",
            Self::PayloadChanged => "its details were changed after it was written",
            Self::PayloadMissing => "its details were removed, and not by an erasure",
            Self::PayloadAdded => "details were added to it after it was written",
            Self::NotLinked => "it is not in the chain",
            Self::NotAsKept => {
                "its fingerprint is not the one kept outside the database, so it or an entry before it was changed"
            }
            Self::CutOff => {
                "it was there when its fingerprint was kept outside the database, and is gone"
            }
        }
    }
}

/// The first place a chain does not hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Broken {
    /// Which entry, unless its link itself is missing.
    pub entry: Option<Ulid>,
    /// Its place in the chain; none for one that has no link.
    pub position: Option<i64>,
    pub why: Break,
}

/// What a check of one company's chain found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    /// How many entries hold, up to the first that does not.
    pub entries: i64,
    /// How many of those have an erased payload.
    pub erased: i64,
    /// How many of those were there before the chain began, and when it did:
    /// it says nothing of what happened to them until then.
    pub from_before: i64,
    pub began: Option<Timestamp>,
    /// The fingerprint of the last of them, for the next digest.
    pub last: Option<String>,
    pub broken: Option<Broken>,
}

impl Checked {
    /// What a digest of the chain says now; none when it is broken or empty.
    #[must_use]
    pub fn now(&self) -> Option<Kept> {
        let hash = self.last.clone().filter(|_| self.broken.is_none())?;
        Some(Kept {
            entries: self.entries,
            hash,
        })
    }
}

/// A link with its entry and payload, each field as the text it was
/// fingerprinted as. Times are microseconds since 1970.
#[derive(db::FromRow)]
struct Link {
    position: i64,
    entry_id: Ulid,
    document_id: Option<String>,
    payload_hash: Option<String>,
    previous: Option<String>,
    document_previous: Option<String>,
    from_before: bool,
    chained_at: i64,
    hash: String,
    log_id: Option<String>,
    occurred_at: Option<String>,
    actor_id: Option<String>,
    action: Option<String>,
    subject_type: Option<String>,
    subject_id: Option<String>,
    version: Option<String>,
    ip: Option<String>,
    device: Option<String>,
    bucket: Option<String>,
    has_payload: bool,
    erased: bool,
    secret: Option<String>,
    payload: Option<String>,
}

fn sha256(parts: &[&[u8]]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part);
    }
    hex::encode(hasher.finalize())
}

/// Each field with its length in bytes before it, or a dash when it is not
/// set, so no two links read the same.
fn text(fields: &[Option<&str>]) -> String {
    fields
        .iter()
        .map(|field| field.map_or_else(|| "-".to_owned(), |f| format!("{}:{f}", f.len())))
        .collect::<Vec<_>>()
        .join(",")
}

impl Link {
    /// The fingerprint this link should have.
    fn fingerprint(&self, company: Ulid) -> String {
        let (company, position) = (company.to_string(), self.position.to_string());
        let (from_before, chained_at) = (self.from_before.to_string(), self.chained_at.to_string());
        sha256(&[text(&[
            Some(FORMAT),
            Some(&company),
            Some(&position),
            self.previous.as_deref(),
            self.document_id.as_deref(),
            self.document_previous.as_deref(),
            Some(&from_before),
            Some(&chained_at),
            self.log_id.as_deref(),
            self.occurred_at.as_deref(),
            self.actor_id.as_deref(),
            self.action.as_deref(),
            self.subject_type.as_deref(),
            self.subject_id.as_deref(),
            self.version.as_deref(),
            self.ip.as_deref(),
            self.device.as_deref(),
            self.bucket.as_deref(),
            self.payload_hash.as_deref(),
        ])
        .as_bytes()])
    }

    /// What is wrong with the payload, if anything.
    fn payload_break(&self) -> laravel::Result<Option<Break>> {
        if self.erased {
            return Ok(None);
        }
        let Some(expected) = &self.payload_hash else {
            return Ok(self.has_payload.then_some(Break::PayloadAdded));
        };
        let (Some(secret), Some(payload)) = (&self.secret, &self.payload) else {
            return Ok(Some(Break::PayloadMissing));
        };
        let secret = hex::decode(secret).map_err(|e| laravel::Error::msg(e.to_string()))?;
        let found = sha256(&[&secret, payload.as_bytes()]);
        Ok((found != *expected).then_some(Break::PayloadChanged))
    }
}

/// How a chain was when a digest of it was kept outside the database: how
/// many entries it had, and the fingerprint of the last (W5.2).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Kept {
    pub entries: i64,
    pub hash: String,
}

/// Check `company`'s chain from its first entry to its last, or to the first
/// that does not fit, also with every digest in `kept`.
///
/// # Errors
///
/// Returns the database's error.
pub async fn check(company: Ulid, kept: &BTreeSet<Kept>) -> laravel::Result<Checked> {
    tenancy::within(company, async |tx| {
        let mut checked = Checked::default();
        let mut kept = kept.iter().peekable();
        let mut of_documents: HashMap<String, String> = HashMap::new();
        loop {
            let links = links_after(tx, checked.entries).await?;
            let last = links.len() < usize::try_from(BATCH).unwrap_or(usize::MAX);
            for link in links {
                let position = checked.entries + 1;
                let before = link
                    .document_id
                    .as_ref()
                    .and_then(|document| of_documents.get(document));
                let why = if link.position != position {
                    Some(Break::LinkMissing)
                } else if link.log_id.is_none() {
                    Some(Break::EntryMissing)
                } else if link.fingerprint(company) != link.hash {
                    Some(Break::Changed)
                } else if link.previous != checked.last {
                    Some(Break::OutOfPlace)
                } else if link.document_previous.as_ref() != before {
                    Some(Break::DocumentOutOfPlace)
                } else {
                    link.payload_break()?
                };
                let mut as_kept = true;
                while let Some(digest) = kept.next_if(|digest| digest.entries <= position) {
                    as_kept &= digest.hash == link.hash;
                }
                let why = why.or_else(|| (!as_kept).then_some(Break::NotAsKept));
                if let Some(why) = why {
                    checked.broken = Some(Broken {
                        entry: (why != Break::LinkMissing).then_some(link.entry_id),
                        position: Some(position),
                        why,
                    });
                    return Ok(checked);
                }
                checked.entries = position;
                checked.erased += i64::from(link.erased);
                if link.from_before {
                    checked.from_before += 1;
                    checked.began = Some(Timestamp::from_microsecond(link.chained_at)?);
                }
                if let Some(document) = link.document_id {
                    of_documents.insert(document, link.hash.clone());
                }
                checked.last = Some(link.hash);
            }
            if last {
                break;
            }
        }
        checked.broken = not_linked(tx).await?.map(|entry| Broken {
            entry: Some(entry),
            position: None,
            why: Break::NotLinked,
        });
        if checked.broken.is_none() && kept.next().is_some() {
            checked.broken = Some(Broken {
                entry: None,
                position: Some(checked.entries + 1),
                why: Break::CutOff,
            });
        }
        Ok(checked)
    })
    .await
}

async fn links_after(tx: &mut Transaction<'_>, position: i64) -> laravel::Result<Vec<Link>> {
    db::query!(
        tx,
        "SELECT c.position, c.entry_id, c.document_id, c.payload_hash, c.previous, c.document_previous,
                c.from_before, (extract(epoch FROM c.chained_at) * 1000000)::bigint AS chained_at, c.hash,
                l.id AS log_id, (extract(epoch FROM l.occurred_at) * 1000000)::bigint::text AS occurred_at,
                l.actor_id::text AS actor_id, l.action, l.subject_type, l.subject_id, l.version::text AS version,
                l.ip::text AS ip, l.device, (extract(epoch FROM l.bucket) * 1000000)::bigint::text AS bucket,
                p.entry_id IS NOT NULL AS has_payload, p.redacted_at IS NOT NULL AS erased,
                encode(p.secret, 'hex') AS secret, p.payload::text AS payload
         -- These links first, then what each is about: joined the other way
         -- round, each batch reads the whole log (Q5, D-174).
         FROM (SELECT * FROM activity_chain WHERE position > {position}
               ORDER BY position LIMIT {BATCH}) c
         LEFT JOIN activity_log l ON l.company_id = c.company_id AND l.id = c.entry_id
         LEFT JOIN activity_payloads p ON p.company_id = c.company_id AND p.entry_id = c.entry_id
         ORDER BY c.position"
    )
    .select_as::<Link>()
    .await
}

/// The oldest entry that has no link.
async fn not_linked(tx: &mut Transaction<'_>) -> laravel::Result<Option<Ulid>> {
    db::query!(
        tx,
        "SELECT l.id FROM activity_log l
         WHERE NOT EXISTS (SELECT 1 FROM activity_chain c WHERE c.company_id = l.company_id AND c.entry_id = l.id)
         ORDER BY l.occurred_at, l.id LIMIT 1"
    )
    .scalar()
    .await
}
