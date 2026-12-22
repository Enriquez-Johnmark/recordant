//! Documents. The Document page (W2.13, D-158) is for everyone who can View
//! its Folder, and shows what their level allows: View gets its details and
//! the Official Version, and nothing says another Version or a log exists;
//! Contribute also every Version and the changes made; Manage also who opened
//! it and everyone who can. Opening the page is not an access entry: it shows
//! no file (D-158).
//!
//! Moving a filed Document to another Folder (W2.7) needs Manage
//! where the Document is and Contribute where it goes (D-151), and changes
//! who can open it at once. Changing its details or type (W2.5) needs
//! Contribute on its Folder (D-156).

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::invalid;
use serde::Serialize;

use crate::abilities::{self, Ability};
use crate::access::{self, Level};
use crate::activity::{self, DocumentEntry};
use crate::details::{self, Changes};
use crate::folders;
use crate::models::User;
use crate::versions::{self, Official, Row};

/// How many Activity log entries the page shows first, and how many more
/// each "Show more" asks for (D-158).
pub const ENTRIES: i64 = 20;

/// The most one page shows; the Activity page (W5.4) has the rest.
pub const MOST_ENTRIES: i64 = 1000;

#[laravel::query]
pub struct Showing {
    #[default = ENTRIES]
    entries: i64,
}

/// The Folder a Document is in, by its path as the person sees it.
#[derive(Serialize)]
pub struct InFolder {
    id: Ulid,
    path: String,
    level: Level,
}

/// The Versions the person may know of.
#[derive(Serialize)]
#[serde(untagged)]
pub enum Versions {
    /// For View: the Official one alone, if there is one.
    Official {
        official: Option<Official>,
    },
    All {
        all: Vec<Row>,
    },
}

/// The Activity panel: the newest entries, and whether there are more.
#[derive(Serialize)]
pub struct Activity {
    entries: Vec<DocumentEntry>,
    /// How many to ask for to see more; none when these are all.
    more: Option<i64>,
}

pub async fn show(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Query(showing): Query<Showing>,
) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let limit = showing.entries.clamp(ENTRIES, MOST_ENTRIES);
    let (details, folder, versions, activity, (why, everyone)) =
        access::within(access.company, user.id, async |tx, gate| {
            let folder = gate.document(tx, document, Level::View).await?;
            let level = gate.folder(tx, folder, Level::View).await?;
            let paths: HashMap<Ulid, String> = access::folders(tx, user.id, Level::View)
                .await?
                .into_iter()
                .map(|folder| (folder.id, folder.path))
                .collect();
            let versions = if level >= Level::Contribute {
                Versions::All {
                    all: versions::all_of(tx, document).await?,
                }
            } else {
                Versions::Official {
                    official: versions::official_of(tx, document).await?,
                }
            };
            // One more than is shown says whether there are more.
            let entries = activity::of_document(tx, document, level, &paths, limit + 1).await?;
            let activity = entries.map(|mut entries| {
                let more = entries.len() > usize::try_from(limit).unwrap_or(usize::MAX);
                entries.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
                Activity {
                    entries,
                    more: (more && limit < MOST_ENTRIES).then_some(limit + ENTRIES),
                }
            });
            let why = access::why(tx, user.id, folder).await?;
            let everyone = if level >= Level::Manage {
                Some(access::everyone(tx, folder).await?)
            } else {
                None
            };
            let folder = InFolder {
                path: paths.get(&folder).cloned().unwrap_or_default(),
                id: folder,
                level,
            };
            Ok((
                details::read(tx, document, level).await?,
                folder,
                versions,
                activity,
                (why, everyone),
            ))
        })
        .await?;
    Ok(inertia::render(
        "documents/Show",
        props! {
            document => details,
            folder => folder,
            versions => versions,
            why => why,
            // Left out, not sent as null: with View even their names would
            // say that there is more to see (D-158).
            if let Some(activity) = activity {
                activity => activity,
            }
            if let Some(everyone) = everyone {
                everyone => everyone,
            }
        },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct Destination {
    #[validate(required, max_length(26))]
    folder: String,
}

pub async fn move_to(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Valid(form): Valid<Destination>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let Ok(folder) = form.folder.trim().parse::<Ulid>() else {
        invalid!(folder => folders::CANNOT_FILE_THERE);
    };
    folders::move_document(access.company, user.id, document, folder).await?;
    inertia::flash("status", "Document moved.")?;
    Ok(Redirect::to(format!("/folders?folder={folder}")))
}

/// Change a filed Document's title, details or type (W2.5, D-156).
pub async fn update_details(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Valid(form): Valid<Changes>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let folder = details::change(access.company, user.id, document, &form).await?;
    inertia::flash("status", "Details saved.")?;
    Ok(Redirect::to(format!("/folders?folder={folder}")))
}
