//! The Import pages (W15.4, D-220): a company admin brings in a folder or a
//! ZIP file of up to 10,000 files. The browser reads it, says what is in it
//! and sends each file; `src/imports.rs` has the rules. An import is seen by
//! whoever started it alone: a 404 for everyone else.

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::invalid;
use serde::Serialize;

use crate::abilities::{self, Ability};
use crate::access::{self, Level, Seen};
use crate::imports::{self, Asked, Became, Import, Preview, ToSend};
use crate::models::User;
use crate::storage::Storage;
use crate::{details, document_types, tenancy};

/// How many files that need someone the page of an import lists.
const LISTED: i64 = 200;

/// The largest CSV file, in characters.
const LONGEST_DETAILS: usize = 4_000_000;

/// An import with the way to its Folder, for those who can still open it.
#[derive(Serialize)]
struct Shown<T> {
    #[serde(flatten)]
    import: T,
    folder_name: Option<String>,
}

/// `import` with its Folder's name, for someone who may still read it.
fn shown<T>(import: T, folder: Option<Ulid>, folders: &[Seen]) -> Shown<T> {
    let folder = folders.iter().find(|one| Some(one.id) == folder);
    Shown {
        folder_name: folder.map(|folder| folder.name.clone()),
        import,
    }
}

pub async fn index(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let imports = tenancy::within(access.company, async |tx| {
        let folders = access::folders(tx, user.id, Level::View).await?;
        let imports = imports::list(tx, user.id).await?;
        Ok(imports
            .into_iter()
            .map(|one| {
                let folder = one.folder_id;
                shown(one, folder, &folders)
            })
            .collect::<Vec<_>>())
    })
    .await?;
    Ok(inertia::render(
        "imports/Index",
        props! { imports => imports },
    ))
}

#[laravel::query]
pub struct Into {
    folder: Option<String>,
}

pub async fn create(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Query(query): Query<Into>,
) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let (folders, types) = tenancy::within(access.company, async |tx| {
        Ok((
            access::folders(tx, user.id, Level::Manage).await?,
            document_types::offered(tx).await?,
        ))
    })
    .await?;
    let into = query.folder.and_then(|id| id.parse::<Ulid>().ok());
    Ok(inertia::render(
        "imports/New",
        props! {
            into => into.filter(|into| folders.iter().any(|folder| folder.id == *into)),
            folders => folders,
            document_types => types,
            columns => imports::COLUMNS,
            most_files => imports::MOST_FILES,
            largest_said => storage.max_size_said(),
        },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct OneFile {
    path: String,
    size: i64,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ToImport {
    #[serde(default)]
    folder: Option<String>,
    #[serde(default)]
    document_type: Option<String>,
    /// The path of each file and its size. How many is said with the rest.
    files: Vec<OneFile>,
    /// The text of the CSV file.
    #[serde(default)]
    details: Option<String>,
    #[serde(default)]
    day_first: bool,
}

impl ToImport {
    fn asked(&self, storage: &Storage) -> laravel::Result<Asked<'_>> {
        if self
            .details
            .as_ref()
            .is_some_and(|text| text.len() > LONGEST_DETAILS)
        {
            invalid!(details => "This CSV file is too large. Import the folders one after another, each with its own.");
        }
        let id = |typed: &Option<String>| typed.as_ref().and_then(|typed| typed.parse().ok());
        Ok(Asked {
            folder: id(&self.folder),
            document_type: id(&self.document_type),
            files: self
                .files
                .iter()
                .map(|file| (file.path.as_str(), file.size))
                .collect(),
            details: self.details.as_deref(),
            day_first: self.day_first,
            largest: storage.max_size(),
        })
    }
}

pub async fn check(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Valid(form): Valid<ToImport>,
) -> laravel::Result<Json<Preview>> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let asked = form.asked(&storage)?;
    Ok(Json(imports::check(access.company, user.id, &asked).await?))
}

/// Start it. The browser, which has the files, is told its id and what to
/// send.
pub async fn store(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Valid(form): Valid<ToImport>,
) -> laravel::Result<Json<Started>> {
    let company = abilities::require(&session, user.id, Ability::Admin)
        .await?
        .company;
    let asked = form.asked(&storage)?;
    let id = imports::start(company, user.id, &asked).await?;
    let files = imports::to_send(company, user.id, id).await?;
    Ok(Json(Started { id, files }))
}

#[derive(Serialize)]
pub struct Started {
    id: Ulid,
    files: Vec<ToSend>,
}

pub async fn show(
    user: Authenticated<User>,
    session: Session,
    Params(import): Params<Ulid>,
) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let (import, files): (Option<Shown<Import>>, Vec<Became>) =
        tenancy::within(access.company, async |tx| {
            let folders = access::folders(tx, user.id, Level::View).await?;
            let found = imports::of(tx, user.id, import).await?;
            let files = imports::report(tx, user.id, import, Some(LISTED)).await?;
            let found = found.map(|one| {
                let folder = one.folder_id;
                shown(one, folder, &folders)
            });
            Ok((found, files))
        })
        .await?;
    let Some(import) = import else {
        laravel::abort!(404)
    };
    Ok(inertia::render(
        "imports/Show",
        props! { import => import, files => files, listed => LISTED },
    ))
}

/// What is still to be sent, for a browser that carries on.
pub async fn to_send(
    user: Authenticated<User>,
    session: Session,
    Params(import): Params<Ulid>,
) -> laravel::Result<Json<Vec<ToSend>>> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    Ok(Json(
        imports::to_send(access.company, user.id, import).await?,
    ))
}

pub async fn report(
    user: Authenticated<User>,
    session: Session,
    Params(import): Params<Ulid>,
) -> laravel::Result<Download> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let files = tenancy::within(access.company, async |tx| {
        imports::report(tx, user.id, import, None).await
    })
    .await?;
    let name = format!("import-report-{}.csv", details::today()?);
    Ok(Download::new(name, imports::written(&files)))
}

pub async fn stop(
    user: Authenticated<User>,
    session: Session,
    Params(import): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    imports::stop(access.company, user.id, import).await?;
    Ok(Redirect::to(format!("/imports/{import}")))
}
