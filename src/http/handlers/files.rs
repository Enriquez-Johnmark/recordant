//! The Documents on a Contact's or a Project's page (W6.4, D-113, D-180):
//! those linked to it that the reader can open, what someone who can file
//! somewhere needs to attach a file there (`uploads::start_for_contact` and
//! `start_for_project`), and their own files on the way.

use laravel::db::Transaction;
use laravel::str::Ulid;
use serde::Serialize;

use super::inbox;
use super::uploads::Arriving;
use crate::abilities::{Abilities, Ability};
use crate::access::{self, Gate, Level, Seen};
use crate::links::{self, ItsDocuments, LinkType, To};
use crate::{attaching, checklists, document_types, requests};

#[derive(Serialize)]
struct Folder {
    id: Ulid,
    path: String,
}

#[derive(Serialize)]
struct DocumentType {
    id: Ulid,
    name: String,
    /// The Folder it starts with, when they can file there.
    folder: Option<Ulid>,
    /// `official` or `draft`: how it is filed.
    file_as: String,
}

/// What the form to attach a file offers.
#[derive(Serialize)]
pub(super) struct Attach {
    document_types: Vec<DocumentType>,
    folders: Vec<Folder>,
    link_types: Vec<LinkType>,
}

impl Attach {
    /// What someone who can file into `folders` chooses from; none when
    /// there are none.
    pub(super) async fn of(
        tx: &mut Transaction<'_>,
        folders: Vec<Seen>,
    ) -> laravel::Result<Option<Self>> {
        if folders.is_empty() {
            return Ok(None);
        }
        let defaults = attaching::defaults(tx, &folders).await?;
        Ok(Some(Self {
            document_types: document_types::offered(tx)
                .await?
                .into_iter()
                .map(|one| DocumentType {
                    file_as: one.files_as(&one.default_file_as).to_owned(),
                    folder: defaults.get(&one.id).copied(),
                    id: one.id,
                    name: one.name,
                })
                .collect(),
            folders: folders
                .into_iter()
                .map(|folder| Folder {
                    id: folder.id,
                    path: folder.path,
                })
                .collect(),
            link_types: links::offered(tx).await?,
        }))
    }
}

pub(super) struct Files {
    pub documents: ItsDocuments,
    /// None for someone who can file nowhere.
    pub attach: Option<Attach>,
    pub arriving: Vec<Arriving>,
    /// None for someone who may not change it.
    pub requests: Option<requests::OnRecord>,
    pub checklist: checklists::OnRecord,
}

impl Files {
    pub(super) async fn of(
        tx: &mut Transaction<'_>,
        gate: &Gate,
        (user, abilities): (i64, Abilities),
        record: (To, Ulid),
        (document_type, page): (Option<Ulid>, i64),
    ) -> laravel::Result<Self> {
        let mut seen = access::folders(tx, user, Level::View).await?;
        let files_somewhere = seen.iter().any(|folder| folder.level >= Level::Contribute);
        let can_change = files_somewhere || abilities.has(Ability::Admin);
        let mut checklist = checklists::on_record(tx, record, can_change).await?;
        let asked = (&seen[..], &checklist.asks()[..]);
        // What is on its way comes first, or a file that is filed in between
        // would be in neither list, and the page would never ask again.
        let arriving = inbox::on_the_way(tx, user, record).await?;
        let documents = links::documents(tx, gate, record, asked, document_type, page).await?;
        checklist.stands(&documents.types);
        seen.retain(|folder| folder.level >= Level::Contribute);
        let mut attach = Attach::of(tx, seen).await?;
        if let Some(attach) = &mut attach {
            attach.link_types.retain(|one| one.is_for(record.0));
        }
        let requests = if can_change {
            Some(requests::on_record(tx, (user, abilities), record).await?)
        } else {
            None
        };
        Ok(Self {
            documents,
            attach,
            arriving,
            requests,
            checklist,
        })
    }
}
