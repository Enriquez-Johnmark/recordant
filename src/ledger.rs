//! The ledger of permanent deletes, outside the database (W7.4, D-084,
//! D-100, D-199).
//!
//! A restore from backup brings back what was deleted since that backup.
//! So each permanent delete is written down where a restore of the database
//! does not reach, and `restore:finish` deletes it again before anyone signs
//! in. An entry holds ids, a time and the category: no name, and not the
//! reason, which someone typed.
//!
//! [`note`] adds it in the transaction that deletes, and the database
//! refuses a delete without it. The scheduler copies what is noted every
//! minute. Like a digest's (`src/digests.rs`), an entry's name says all of
//! it, so that listing the bucket is enough.

use aws_sdk_s3::types::ChecksumAlgorithm;
use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::time::Timestamp;
use laravel::time::civil::DateTime;
use serde_json::json;

use crate::storage::{Storage, s3_error};
use crate::trash::Category;

/// What was deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// A Document with every Version of it.
    Document(Ulid),
    /// One Version; its Document stayed.
    Version(Ulid),
    /// A whole company that left (W7.3, D-200).
    Company(Ulid),
    /// A Contact that was erased (W11.4, D-215).
    Contact(Ulid),
    /// The details of one Activity log entry, which stays.
    Entry(Ulid),
    /// A Fact that was erased (W14.12, D-222).
    Fact(Ulid),
    /// A comment that was deleted (W10.6, D-230).
    Comment(Ulid),
}

impl Item {
    /// The stored name of its kind, and its id.
    #[must_use]
    pub const fn parts(self) -> (&'static str, Ulid) {
        match self {
            Self::Document(id) => ("document", id),
            Self::Version(id) => ("version", id),
            Self::Company(id) => ("company", id),
            Self::Contact(id) => ("contact", id),
            Self::Entry(id) => ("entry", id),
            Self::Fact(id) => ("fact", id),
            Self::Comment(id) => ("comment", id),
        }
    }

    fn from_parts(kind: &str, id: &str) -> Option<Self> {
        let id = id.parse().ok()?;
        match kind {
            "document" => Some(Self::Document(id)),
            "version" => Some(Self::Version(id)),
            "company" => Some(Self::Company(id)),
            "contact" => Some(Self::Contact(id)),
            "entry" => Some(Self::Entry(id)),
            "fact" => Some(Self::Fact(id)),
            "comment" => Some(Self::Comment(id)),
            _ => None,
        }
    }
}

/// One permanent delete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deleted {
    pub at: Timestamp,
    pub item: Item,
    pub category: Category,
}

const TIME: &str = "%Y%m%dT%H%M%SZ";

fn name(company: Ulid, deleted: &Deleted) -> String {
    let (kind, id) = deleted.item.parts();
    let (at, category) = (deleted.at.strftime(TIME), deleted.category.name());
    format!("{company}/{at}-{kind}-{id}-{category}.json")
}

fn read(name: &str) -> Option<Deleted> {
    let (_, name) = name.strip_suffix(".json")?.rsplit_once('/')?;
    let mut parts = name.split('-');
    let (at, kind, id, category) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let at = DateTime::strptime(TIME, at).ok()?;
    Some(Deleted {
        at: at.in_tz("UTC").ok()?.timestamp(),
        item: Item::from_parts(kind, id)?,
        category: Category::from_name(category).filter(|_| parts.next().is_none())?,
    })
}

/// Note that `item` is being deleted, in the transaction that deletes it.
///
/// # Errors
///
/// Returns the database's error.
pub async fn note(
    tx: &mut Transaction<'_>,
    company: Ulid,
    item: Item,
    category: Category,
) -> laravel::Result<()> {
    let (id, (kind, item), category) = (str::ulid(), item.parts(), category.name());
    db::query!(
        tx,
        "INSERT INTO deletions_due (company_id, id, kind, item_id, category)
         VALUES ({company}, {id}, {kind}, {item}, {category})"
    )
    .insert()
    .await?;
    Ok(())
}

#[derive(db::FromRow)]
struct Due {
    company_id: Ulid,
    id: Ulid,
    kind: String,
    item_id: String,
    category: String,
    deleted_at: Timestamp,
}

/// Keep outside the database what was noted since the last time, and say
/// how many there were. After a failure one may be kept twice, under the
/// same name.
///
/// # Errors
///
/// Returns the database's or the storage's error; what is left waits.
pub async fn copy_outside(storage: &Storage) -> laravel::Result<usize> {
    let mut copied = 0;
    loop {
        let due = db::query!(
            "SELECT company_id, id, kind, item_id, category, deleted_at FROM deletions_to_copy()"
        )
        .select_as::<Due>()
        .await?;
        if due.is_empty() {
            return Ok(copied);
        }
        for Due {
            company_id: company,
            id,
            kind,
            item_id,
            category,
            deleted_at: at,
        } in due
        {
            let (Some(item), Some(category)) = (
                Item::from_parts(&kind, &item_id),
                Category::from_name(&category),
            ) else {
                return Err(laravel::Error::msg("a deletion of an unknown kind"));
            };
            let deleted = Deleted { at, item, category };
            let says = json!({
                "format": "recordant-deletion-1",
                "company": company,
                "kind": kind,
                "id": item_id,
                "category": category.name(),
                "deleted_at": at.to_string(),
            });
            storage
                .ledger()?
                .put_object()
                .bucket(&storage.ledger_bucket)
                .key(name(company, &deleted))
                .content_type("application/json")
                // A bucket with a lock takes nothing without a checksum.
                .checksum_algorithm(ChecksumAlgorithm::Sha256)
                .body(serde_json::to_vec(&says)?.into())
                .send()
                .await
                .map_err(s3_error)?;
            db::query!("SELECT deletion_copied({company}, {id})")
                .statement()
                .await?;
            copied += 1;
        }
    }
}

/// What was deleted from `company` since `since`, oldest first.
///
/// # Errors
///
/// Returns the storage error, or one when something else is there.
pub async fn since(
    storage: &Storage,
    company: Ulid,
    since: Timestamp,
) -> laravel::Result<Vec<Deleted>> {
    let mut found = Vec::new();
    // In the order of their names, which begin with the time.
    for name in storage.every_deletion(&format!("{company}/")).await? {
        let deleted = read(&name).ok_or_else(|| {
            laravel::Error::msg(format!("{name} is in the ledger and is not one of ours"))
        })?;
        if deleted.at >= since {
            found.push(deleted);
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use laravel::str::Ulid;

    use super::{Category, Deleted, Item, Timestamp, name, read};

    #[test]
    fn an_entrys_name_says_all_of_it() {
        let id = Ulid::from_parts(3, 4);
        for item in [Item::Document(id), Item::Version(id), Item::Company(id)] {
            for category in Category::ALL {
                let deleted = Deleted {
                    at: Timestamp::constant(1_798_358_400, 0),
                    item,
                    category,
                };
                let name = name(Ulid::from_parts(1, 2), &deleted);
                assert_eq!(read(&name), Some(deleted), "{name}");
                for other in [
                    name.replace(".json", ""),
                    name.replace(".json", "-more.json"),
                    name.replace(category.name(), "other"),
                    name.replace('T', "U"),
                    name.replace(&id.to_string(), "1"),
                    name.replace(item.parts().0, "folder"),
                    "notes.json".to_owned(),
                ] {
                    assert_eq!(read(&other), None, "{other}");
                }
            }
        }
    }
}
