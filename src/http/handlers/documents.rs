//! Documents. The Document page (W2.13, D-158) is for everyone who can View
//! its Folder, and shows what their level allows: View gets its details and
//! the Official Version, and nothing says another Version or a log exists;
//! Contribute also every Version and the changes made; Manage also who opened
//! it and everyone who can. A related Document (W9.2, D-166) is shown only to
//! someone who can open that one too. Opening the page is not an access entry: it shows
//! no file (D-158).
//!
//! Moving a filed Document to another Folder (W2.7) needs Manage
//! where the Document is and Contribute where it goes (D-151), and changes
//! who can open it at once. Changing its details or type (W2.5) needs
//! Contribute on its Folder (D-156).

use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::db::Transaction;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::invalid;
use serde::Serialize;

use crate::abilities::{self, Ability};
use crate::access::{self, Everyone, Gate, Level, WayIn};
use crate::activity::{self, DocumentEntry};
use crate::activity_words::Names;
use crate::comments;
use crate::details::{self, Changes, Details};
use crate::document_types::{self, DocumentType};
use crate::fact_proposals;
use crate::facts;
use crate::findings::{self, OnDocument};
use crate::folders;
use crate::holds;
use crate::http::handlers::shared;
use crate::http::handlers::uploads::{self, Arriving};
use crate::links::{self, LinkType, Linked};
use crate::models::User;
use crate::projects;
use crate::reading;
use crate::relations::{self, Related};
use crate::retention;
use crate::scan_mail;
use crate::sharing;
use crate::templates;
use crate::upload_links;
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
    #[default = comments::SHOWN]
    comments: i64,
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
        official: Option<Box<Official>>,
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

/// A Folder the Document can be moved to.
#[derive(Serialize)]
pub struct Target {
    id: Ulid,
    path: String,
}

/// All the page shows. What the person's level does not allow is `None`,
/// which leaves it out of the page's data by name too: with View even the
/// names would say that there is more to see (D-158).
struct Shown {
    document: Details,
    folder: InFolder,
    versions: Versions,
    why: Vec<WayIn>,
    /// The types it can be changed to, from Contribute.
    types: Option<Vec<DocumentType>>,
    activity: Option<Activity>,
    /// The legal holds it is on or can be put on, for an admin (W11.2, D-235).
    holds: Option<holds::OnDocument>,
    /// How long it is kept (W11.1, D-236).
    retention: retention::OnDocument,
    /// What people said of it, from Contribute (W10.6, D-230).
    comments: Option<comments::OnDocument>,
    /// Where it can be moved, with Manage.
    targets: Option<Vec<Target>>,
    everyone: Option<Everyone>,
    /// The Documents related to it that the person can open (W9.2).
    related: Vec<Related>,
    /// The Contacts and Projects it is linked to (W6.3, D-179).
    links: Vec<Linked>,
    /// The types a new Link can have, from Contribute.
    link_types: Option<Vec<LinkType>>,
    /// The person's own new Versions on their way, from Contribute.
    arriving: Option<Vec<Arriving>>,
    /// It has places to fill, and they may use it (W14.10).
    template: bool,
    /// The number in a code and the line items on its pages (W14.5).
    found: OnDocument,
    /// What it says of Contacts and Projects (W14.12, D-222).
    facts: facts::OnDocument,
    /// Those AI proposes, from Contribute (W14.15, D-263).
    proposed: Option<fact_proposals::OnDocument>,
    /// Its links for people outside, from Contribute (W12.1, D-248).
    sharing: Option<sharing::OnDocument>,
}

pub async fn show(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Query(showing): Query<Showing>,
) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let limit = showing.entries.clamp(ENTRIES, MOST_ENTRIES);
    let shown = access::within(access.company, user.id, async |tx, gate| {
        let admin = access.abilities.has(Ability::Admin);
        let mut shown = read(tx, gate, (user.id, admin), document, limit).await?;
        shown.comments =
            comments::of(tx, user.id, document, shown.folder.level, showing.comments).await?;
        shown.sharing = sharing::of_document(tx, user.id, document, shown.folder.level).await?;
        if admin {
            shown.holds = Some(holds::of_document(tx, document).await?);
        }
        shown.template = access.abilities.has(Ability::Download)
            && !templates::list(tx, gate, &[], Some(document))
                .await?
                .is_empty();
        Ok(shown)
    })
    .await?;
    Ok(inertia::render(
        "documents/Show",
        props! {
            document => shown.document,
            folder => shown.folder,
            versions => shown.versions,
            why => shown.why,
            related => shown.related,
            links => shown.links,
            template => shown.template,
            found => shown.found,
            facts => shown.facts,
            if let Some(proposed) = shown.proposed {
                proposed => proposed,
            }
            retention => shown.retention,
            if let Some(link_types) = shown.link_types {
                link_types => link_types,
            }
            if let Some(types) = shown.types {
                types => types,
            }
            if let Some(activity) = shown.activity {
                activity => activity,
            }
            if let Some(holds) = shown.holds {
                holds => holds,
            }
            if let Some(sharing) = shown.sharing {
                sharing => sharing,
                new_link => shared::new_link(&session, document),
            }
            if let Some(comments) = shown.comments {
                comments => comments,
            }
            if let Some(targets) = shown.targets {
                targets => targets,
            }
            if let Some(everyone) = shown.everyone {
                everyone => everyone,
            }
            if let Some(arriving) = shown.arriving {
                arriving => arriving,
            }
        },
    ))
}

async fn read(
    tx: &mut Transaction<'_>,
    gate: &mut Gate,
    (user, admin): (i64, bool),
    document: Ulid,
    limit: i64,
) -> laravel::Result<Shown> {
    let folder = gate.document(tx, document, Level::View).await?;
    let level = gate.folder(tx, folder, Level::View).await?;
    let (contributes, manages) = (level >= Level::Contribute, level >= Level::Manage);
    let folders = access::folders(tx, user, Level::View).await?;
    let names = Names {
        folders: folders.iter().map(|f| (f.id, f.path.clone())).collect(),
        projects: projects::word(tx).await?,
        // Whoever sent it, for those who may read that (W12.3).
        outside: if level >= Level::Contribute {
            let mut names = upload_links::names_on(tx, document).await?;
            names.extend(scan_mail::names_on(tx, document).await?);
            names
        } else {
            HashMap::new()
        },
        ..Names::default()
    };
    let details = details::read(tx, document, level).await?;
    // Before the Versions: a file whose checks end in between is then in both,
    // and the page asks once more. The other way round it would be in neither,
    // and the page would never ask again.
    let arriving = if contributes {
        Some(uploads::arriving(tx, user, document).await?)
    } else {
        None
    };
    let versions = if contributes {
        let mut all = versions::all_of(tx, document, details.type_id, user, level).await?;
        if admin && manages {
            let finished = reading::finished(tx, document).await?;
            for version in &mut all {
                version.can.read_again = finished.contains(&version.id);
            }
        }
        Versions::All { all }
    } else {
        Versions::Official {
            official: versions::official_of(tx, document).await?.map(Box::new),
        }
    };
    // One more than is shown says whether there are more.
    let entries = activity::of_document(tx, user, document, level, &names, limit + 1).await?;
    let activity = entries.map(|mut entries| {
        let shown = usize::try_from(limit).unwrap_or(usize::MAX);
        let more = entries.len() > shown;
        entries.truncate(shown);
        Activity {
            entries,
            more: (more && limit < MOST_ENTRIES).then_some(limit + ENTRIES),
        }
    });
    let facts = facts::of_document(tx, gate, document, level).await?;
    let proposed =
        fact_proposals::of_document(tx, gate, (user, level), document, &facts.usual).await?;
    Ok(Shown {
        template: false,
        holds: None,
        comments: None,
        sharing: None,
        found: findings::of_document(tx, document, level).await?,
        facts,
        proposed,
        retention: retention::of_document(tx, document).await?,
        types: if contributes {
            Some(document_types::for_document(tx, details.type_id).await?)
        } else {
            None
        },
        targets: manages.then(|| {
            folders
                .into_iter()
                .filter(|target| target.level >= Level::Contribute && target.id != folder)
                .map(|target| Target {
                    id: target.id,
                    path: target.path,
                })
                .collect()
        }),
        everyone: if manages {
            Some(access::everyone(tx, folder).await?)
        } else {
            None
        },
        arriving,
        why: access::why(tx, user, folder).await?,
        related: relations::of(tx, gate, document, level).await?,
        links: links::of(tx, document).await?,
        link_types: if contributes {
            Some(links::offered(tx).await?)
        } else {
            None
        },
        folder: InFolder {
            path: names.folders.get(&folder).cloned().unwrap_or_default(),
            id: folder,
            level,
        },
        document: details,
        versions,
        activity,
    })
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
    details::change(access.company, user.id, document, &form).await?;
    inertia::flash("status", "Details saved.")?;
    Ok(Redirect::to(format!("/documents/{document}")))
}
