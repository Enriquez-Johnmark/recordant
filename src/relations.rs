//! Related documents (W9.2, D-040, D-166): an amendment, a replacement or an
//! attachment is a Document of its own, joined to the one it belongs to.
//!
//! - A relation changes neither Document: both stay in force, with their
//!   Versions, state and Folder.
//! - It is seen only by someone who can open both. Everyone else gets no
//!   count, no name and no Activity log entry of it (D-056); so does
//!   everyone while the other Document is in Trash. The queries are
//!   [`access::Gate::related`] and [`access::Gate::to_relate`], which join
//!   the Folder check.
//! - Whoever has Contribute on one of the two and can open the other adds
//!   and removes it. Nobody's access changes, so no password is asked for.
//! - Each change is one entry on each of the two Documents, which name the
//!   other by its key: its title is read when the entry is, by someone who
//!   may know it.

use laravel::db;
use laravel::db::Transaction;
use laravel::str::{self, Ulid};
use laravel::validation::invalid;
use serde::Serialize;

use crate::access::{self, Gate, Level};
use crate::activity::{self, Event};

/// What a person is told when the other Document is not one they can open,
/// whether or not it exists.
pub const CHOOSE: &str = "Choose a Document from the list.";
pub const ITSELF: &str = "A Document can't be related to itself.";
/// The same relation, read from either side.
pub const ALREADY: &str = "These two Documents already have this relation, one way or the other.";
/// For a relation that is not one of [`Relation`].
pub const UNKNOWN: &str = "Choose how the two are related.";

/// What a Document is to the other, as its own page says it. Each of the
/// three kinds the database keeps is read from both sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    Amends,
    AmendedBy,
    Replaces,
    ReplacedBy,
    AttachmentOf,
    HasAttachment,
}

impl Relation {
    pub const ALL: [Self; 6] = [
        Self::Amends,
        Self::AmendedBy,
        Self::Replaces,
        Self::ReplacedBy,
        Self::AttachmentOf,
        Self::HasAttachment,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Amends => "amends",
            Self::AmendedBy => "amended_by",
            Self::Replaces => "replaces",
            Self::ReplacedBy => "replaced_by",
            Self::AttachmentOf => "attachment_of",
            Self::HasAttachment => "has_attachment",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|relation| relation.name() == name)
    }

    /// The same relation from the other Document's side.
    #[must_use]
    pub const fn other_side(self) -> Self {
        match self {
            Self::Amends => Self::AmendedBy,
            Self::AmendedBy => Self::Amends,
            Self::Replaces => Self::ReplacedBy,
            Self::ReplacedBy => Self::Replaces,
            Self::AttachmentOf => Self::HasAttachment,
            Self::HasAttachment => Self::AttachmentOf,
        }
    }

    /// Whether the kept row reads from this side: "amends", not "is amended
    /// by".
    const fn kept_from_here(self) -> bool {
        matches!(self, Self::Amends | Self::Replaces | Self::AttachmentOf)
    }

    /// The kind the database keeps, which is the name from its side.
    const fn kind(self) -> &'static str {
        if self.kept_from_here() {
            self.name()
        } else {
            self.other_side().name()
        }
    }

    /// As it reads after "it", in the Activity log.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::Amends => "amends",
            Self::AmendedBy => "is amended by",
            Self::Replaces => "replaces",
            Self::ReplacedBy => "is replaced by",
            Self::AttachmentOf => "is an attachment of",
            Self::HasAttachment => "has the attachment",
        }
    }
}

/// A Document related to the one whose page this is, which the person can
/// open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Related {
    /// The relation's own key.
    pub id: Ulid,
    pub relation: Relation,
    pub document: Known,
    /// The person may remove the relation.
    pub can_remove: bool,
}

/// A Document as a list of them names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Known {
    pub id: Ulid,
    pub title: String,
    pub type_name: String,
    pub reference: Option<String>,
    pub document_date: Option<String>,
}

/// The Documents related to `document` that the person can open, for someone
/// holding `level` on its Folder.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn of(
    tx: &mut Transaction<'_>,
    gate: &Gate,
    document: Ulid,
    level: Level,
) -> laravel::Result<Vec<Related>> {
    gate.related(tx, document)
        .await?
        .into_iter()
        .map(|row| {
            let kept = Relation::from_name(&row.kind)
                .ok_or_else(|| laravel::Error::msg("a relation of no known kind"))?;
            Ok(Related {
                id: row.relation_id,
                relation: if row.from_here {
                    kept
                } else {
                    kept.other_side()
                },
                can_remove: level.max(Level::from_rank(row.level_rank)?) >= Level::Contribute,
                document: Known {
                    id: row.id,
                    title: row.title,
                    type_name: row.type_name,
                    reference: row.reference,
                    document_date: row.document_date.map(|day| day.to_string()),
                },
            })
        })
        .collect()
}

/// Documents to choose from for a relation of `document`: at most 20 the
/// person can open whose title or reference holds `text`.
///
/// # Errors
///
/// Returns 404 when they cannot open `document`, or the database's error.
pub async fn choices(
    company: Ulid,
    user: i64,
    document: Ulid,
    text: &str,
) -> laravel::Result<Vec<Known>> {
    access::within(company, user, async |tx, gate| {
        gate.document(tx, document, Level::View).await?;
        let found = gate.to_relate(tx, document, text).await?;
        Ok(found
            .into_iter()
            .map(|row| Known {
                id: row.id,
                title: row.title,
                type_name: row.type_name,
                reference: row.reference,
                document_date: row.document_date.map(|day| day.to_string()),
            })
            .collect())
    })
    .await
}

/// Say that `document` has `relation` to `other`.
///
/// # Errors
///
/// Returns 404 when the person cannot open `document`; a validation error on
/// `other` when they cannot open that one, when it is the same Document, or
/// when the two have this relation already; 403 when they have Contribute on
/// neither; or the database's error.
pub async fn add(
    company: Ulid,
    actor: i64,
    document: Ulid,
    relation: Relation,
    other: Ulid,
) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        let folder = gate.document(tx, document, Level::View).await?;
        let Some(there) = gate.document_level(tx, other).await? else {
            invalid!(other => CHOOSE);
        };
        if there < Level::Contribute {
            gate.folder(tx, folder, Level::Contribute).await?;
        }
        if other == document {
            invalid!(other => ITSELF);
        }
        let (from, to) = if relation.kept_from_here() {
            (document, other)
        } else {
            (other, document)
        };
        let (id, kind) = (str::ulid(), relation.kind());
        let added = db::query!(
            tx,
            "INSERT INTO document_relations (company_id, id, kind, from_id, to_id, created_by)
             VALUES ({company}, {id}, {kind}, {from}, {to}, {actor})
             ON CONFLICT (company_id, kind, least(from_id, to_id), greatest(from_id, to_id)) DO NOTHING"
        )
        .update()
        .await?;
        if added == 0 {
            invalid!(other => ALREADY);
        }
        for (document, relation, other) in both_sides(document, relation, other) {
            let event = Event::DocumentRelated {
                document,
                relation,
                other,
            };
            activity::record(tx, company, Some(actor), &event).await?;
        }
        Ok(())
    })
    .await
}

/// Remove the relation `id` of `document`; both Documents stay.
///
/// # Errors
///
/// Returns 404 when the person cannot open both Documents or `document` has
/// no such relation, 403 when they have Contribute on neither, or the
/// database's error.
pub async fn remove(company: Ulid, actor: i64, document: Ulid, id: Ulid) -> laravel::Result<()> {
    access::within(company, actor, async |tx, gate| {
        let folder = gate.document(tx, document, Level::View).await?;
        let level = gate.folder(tx, folder, Level::View).await?;
        let found = of(tx, gate, document, level).await?;
        let Some(related) = found.into_iter().find(|related| related.id == id) else {
            laravel::abort!(404)
        };
        if !related.can_remove {
            gate.folder(tx, folder, Level::Contribute).await?;
        }
        let removed = db::query!(tx, "DELETE FROM document_relations WHERE id = {id}")
            .update()
            .await?;
        // Someone else removed it meanwhile, and logged it.
        if removed == 0 {
            laravel::abort!(404)
        }
        for (document, relation, other) in
            both_sides(document, related.relation, related.document.id)
        {
            let event = Event::DocumentUnrelated {
                document,
                relation,
                other,
            };
            activity::record(tx, company, Some(actor), &event).await?;
        }
        Ok(())
    })
    .await
}

fn both_sides(document: Ulid, relation: Relation, other: Ulid) -> [(Ulid, Relation, Ulid); 2] {
    [
        (document, relation, other),
        (other, relation.other_side(), document),
    ]
}
