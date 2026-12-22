//! The Documents on a Contact's or a Project's page (W6.4, D-113, D-180):
//! those linked to it that the reader can open, what someone who can file
//! somewhere needs to attach a file there (`uploads::start_for_contact` and
//! `start_for_project`), and their own files on the way.

use laravel::db::Transaction;
use laravel::str::Ulid;
use serde::Serialize;

use super::inbox;
use super::uploads::Arriving;
use crate::access::{self, Gate, Level};
use crate::links::{self, ItsDocuments, LinkType, To};
use crate::{attaching, document_types};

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

pub(super) struct Files {
    pub documents: ItsDocuments,
    /// None for someone who can file nowhere.
    pub attach: Option<Attach>,
    pub arriving: Vec<Arriving>,
}

impl Files {
    pub(super) async fn of(
        tx: &mut Transaction<'_>,
        gate: &Gate,
        user: i64,
        record: (To, Ulid),
        (document_type, page): (Option<Ulid>, i64),
    ) -> laravel::Result<Self> {
        let mut seen = access::folders(tx, user, Level::View).await?;
        let documents = links::documents(tx, gate, record, &seen, document_type, page).await?;
        let arriving = inbox::on_the_way(tx, user, record).await?;
        seen.retain(|folder| folder.level >= Level::Contribute);
        let attach = if seen.is_empty() {
            None
        } else {
            let defaults = attaching::defaults(tx, &seen).await?;
            let mut link_types = links::offered(tx).await?;
            link_types.retain(|one| one.is_for(record.0));
            Some(Attach {
                document_types: document_types::offered(tx)
                    .await?
                    .into_iter()
                    .map(|one| DocumentType {
                        folder: defaults.get(&one.id).copied(),
                        id: one.id,
                        name: one.name,
                        file_as: one.default_file_as,
                    })
                    .collect(),
                folders: seen
                    .into_iter()
                    .map(|folder| Folder {
                        id: folder.id,
                        path: folder.path,
                    })
                    .collect(),
                link_types,
            })
        };
        Ok(Self {
            documents,
            attach,
            arriving,
        })
    }
}
