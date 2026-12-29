//! The client portal (W12.2, D-250): the pages of someone outside a company,
//! the link that lets them in, and what they send. `src/portal.rs` decides
//! which companies those are; every page here asks `portal::require` first,
//! which answers 404 for any other.
//!
//! The page where an admin keeps the list of them is here too, and what a
//! Folder's manager opens to them.

use laravel::auth::{Auth, Authenticated};
use laravel::config::Section;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::Value;

use super::invitations::Acceptance;
use super::uploads::{self, Sender, SignParts, StartUpload, Upload};
use super::{auth, versions};
use crate::abilities::{self, Ability};
use crate::access::{self, Level, Outside};
use crate::activity::Origin;
use crate::invitations::{self, Joining};
use crate::models::User;
use crate::portal::{self, Invited, Visit};
use crate::previews::{self, Preview};
use crate::storage::Storage;
use crate::{reentry, requests, serving, tenancy};

/// The page of an invitation's link, which is the one of `invitations.rs`.
fn invitation(opened: Option<&Invited>, offer: &str, signed_in_as: Option<&str>) -> Page {
    inertia::render(
        "invitations/Show",
        props! {
            invitation => opened,
            offer => offer,
            signed_in_as => signed_in_as,
            gone => invitations::GONE,
        },
    )
}

pub async fn show_invitation(
    auth: Auth<User>,
    Params(token): Params<String>,
) -> laravel::Result<Page> {
    let Some(opened) = portal::open_invitation(&token).await? else {
        return Ok(invitation(None, "gone", None));
    };
    let offer = match auth.user().await? {
        Some(user) => {
            if user.is_staff {
                "staff"
            } else if user.email == opened.email {
                "join"
            } else {
                return Ok(invitation(
                    Some(&opened),
                    "other_account",
                    Some(&user.email),
                ));
            }
        }
        None => match User::with_email(&opened.email).await? {
            Some(account) => {
                if account.is_staff {
                    "staff"
                } else {
                    "sign_in"
                }
            }
            None => "new",
        },
    };
    Ok(invitation(Some(&opened), offer, None))
}

fn link(token: &str) -> Redirect {
    Redirect::to(format!("/portal/invitations/{token}"))
}

/// A new person accepts: their account is made, and they go on to set up
/// their second step.
pub async fn accept(
    auth: Auth<User>,
    session: Session,
    Params(token): Params<String>,
    Valid(form): Valid<Acceptance>,
) -> laravel::Result<Redirect> {
    if auth.check().await? {
        return Ok(link(&token));
    }
    let accepted = portal::accept_as_new_person(&token, form.name.trim(), &form.password).await?;
    let Some(user) = accepted else {
        // The link's page says why.
        return Ok(link(&token));
    };
    inertia::flash(
        "status",
        "Your account is ready. Now add a second step for signing in.",
    )?;
    auth::continue_to_second_step(&session, user)
}

/// "Sign in to join" leads here, and signing in back to the link's page.
pub async fn sign_in_to_join(
    _user: Authenticated<User>,
    Params(token): Params<String>,
) -> Redirect {
    link(&token)
}

pub async fn join(
    user: Authenticated<User>,
    Params(token): Params<String>,
) -> laravel::Result<Redirect> {
    Ok(match portal::join(&token, &user).await? {
        Joining::Joined { company_id, .. } => Redirect::to(format!("/portal/{company_id}")),
        Joining::AlreadyMember => Redirect::to("/inbox"),
        Joining::Gone | Joining::NotForYou | Joining::Staff => link(&token),
    })
}

/// The portals of whoever is signed in: with one, that one.
pub async fn index(user: Authenticated<User>) -> laravel::Result<Response> {
    let companies = portal::companies_of(user.id).await?;
    if let [only] = companies.as_slice() {
        return Ok(Redirect::to(format!("/portal/{}", only.id)).into_response());
    }
    Ok(inertia::render("portal/Index", props! { companies => companies }).into_response())
}

/// The company of a portal's page, which its layout names.
#[derive(Serialize)]
struct Host {
    id: Ulid,
    name: String,
    /// They have the portal of another company too.
    others: bool,
}

async fn host(visit: &Visit) -> laravel::Result<Host> {
    Ok(Host {
        id: visit.company,
        name: visit.name.clone(),
        others: portal::companies_of(visit.user).await?.len() > 1,
    })
}

/// A Folder they can open: its place, as far up as it is open to them.
#[derive(Serialize)]
struct Shelf {
    id: Ulid,
    path: String,
}

/// What they are asked for, what they sent, and the Folders open to them.
pub async fn show(
    user: Authenticated<User>,
    Params(company): Params<Ulid>,
) -> laravel::Result<Page> {
    let visit = portal::require(user.id, company).await?;
    let (requests, sent, folders) = tenancy::within(company, async |tx| {
        Ok((
            requests::to_answer(tx, visit.person).await?,
            requests::sent_by(tx, visit.person).await?,
            access::folders(tx, visit.user, Level::View).await?,
        ))
    })
    .await?;
    let folders: Vec<Shelf> = folders
        .into_iter()
        .map(|folder| Shelf {
            id: folder.id,
            path: folder.path,
        })
        .collect();
    Ok(inertia::render(
        "portal/Show",
        props! {
            host => host(&visit).await?,
            requests => requests,
            sent => sent,
            folders => folders,
        },
    ))
}

#[laravel::query]
pub struct Turned {
    page: Option<i64>,
}

#[derive(Serialize)]
struct Listing {
    documents: Vec<Outside>,
    page: i64,
    pages: i64,
    total: i64,
}

/// The Documents in a Folder open to them.
pub async fn show_folder(
    user: Authenticated<User>,
    Params((company, folder)): Params<(Ulid, Ulid)>,
    Query(turned): Query<Turned>,
) -> laravel::Result<Page> {
    let visit = portal::require(user.id, company).await?;
    let (path, listing) = access::within(company, visit.user, async |tx, gate| {
        gate.folder(tx, folder, Level::View).await?;
        let folders = access::folders(tx, visit.user, Level::View).await?;
        let Some(found) = folders.into_iter().find(|one| one.id == folder) else {
            laravel::abort!(404)
        };
        // Far more pages than a Folder has: none of them has anything.
        let page = turned.page.unwrap_or(1).clamp(1, 1_000_000);
        let from = (page - 1) * portal::PER_PAGE;
        let (documents, total) =
            access::outside_documents(tx, visit.user, folder, (from, portal::PER_PAGE)).await?;
        Ok((
            found.path,
            Listing {
                documents,
                page,
                pages: (total + portal::PER_PAGE - 1) / portal::PER_PAGE,
                total,
            },
        ))
    })
    .await?;
    Ok(inertia::render(
        "portal/Folder",
        props! {
            host => host(&visit).await?,
            folder => Shelf { id: folder, path },
            listing => listing,
        },
    ))
}

/// A Document's page there.
#[derive(Serialize)]
struct Shown {
    id: Ulid,
    title: String,
    type_name: Option<String>,
    document_date: Option<laravel::time::civil::Date>,
    folder: Shelf,
    number: i32,
    filename: String,
    media_type: String,
    size: i64,
    unchecked: Option<String>,
    downloads: bool,
    preview: Option<Preview>,
}

pub async fn show_document(
    user: Authenticated<User>,
    Params((company, document)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Page> {
    let visit = portal::require(user.id, company).await?;
    let shown = tenancy::within(company, async |tx| {
        let Some(found) = access::outside_document(tx, visit.user, document).await? else {
            laravel::abort!(404)
        };
        let folder = access::folders(tx, visit.user, Level::View)
            .await?
            .into_iter()
            .find(|one| one.id == found.folder_id);
        let Some(folder) = folder else {
            laravel::abort!(404)
        };
        let version = found.version_id;
        let preview = previews::of(tx, &[version]).await?.remove(&version);
        Ok(Shown {
            id: document,
            title: found.title,
            type_name: found.type_name,
            document_date: found.document_date,
            folder: Shelf {
                id: folder.id,
                path: folder.path,
            },
            number: found.number,
            filename: found.filename,
            media_type: found.media_type,
            size: found.size_bytes,
            unchecked: found.unchecked,
            downloads: found.downloads,
            preview,
        })
    })
    .await?;
    Ok(inertia::render(
        "portal/Document",
        props! { host => host(&visit).await?, document => shown },
    ))
}

/// A page of the Official Version: `serving` gives someone who only looks no
/// other.
pub async fn show_page(
    user: Authenticated<User>,
    storage: Section<Storage>,
    Params((company, document, number, page)): Params<(Ulid, Ulid, i32, i32)>,
    request: Request,
) -> laravel::Result<Response> {
    let visit = portal::require(user.id, company).await?;
    let origin = Origin::of(&request);
    let version = (document, number);
    let shown = serving::page(&storage, company, visit.user, version, page, &origin).await?;
    Ok(versions::shown(shown))
}

pub async fn download(
    user: Authenticated<User>,
    storage: Section<Storage>,
    Params((company, document, number)): Params<(Ulid, Ulid, i32)>,
    request: Request,
) -> laravel::Result<Download> {
    let visit = portal::require(user.id, company).await?;
    let may = tenancy::within(company, async |tx| {
        let found = access::outside_document(tx, visit.user, document).await?;
        Ok(found.is_some_and(|found| found.downloads))
    })
    .await?;
    if !may {
        laravel::abort!(404)
    }
    let origin = Origin::of(&request);
    let version = (document, number);
    let given = serving::original(&storage, company, visit.user, version, &origin).await?;
    Ok(versions::saved(given))
}

/// Begin sending a file for what they are asked for.
pub async fn send(
    user: Authenticated<User>,
    storage: Section<Storage>,
    Params((company, request)): Params<(Ulid, Ulid)>,
    Valid(form): Valid<StartUpload>,
) -> laravel::Result<Json<Value>> {
    let visit = portal::require(user.id, company).await?;
    uploads::begin_answer(&visit, &storage, request, &form).await
}

/// Their own upload, and in whose name it is.
async fn own(visit: &Visit, id: Ulid) -> laravel::Result<(Sender, Upload)> {
    match Upload::find(visit.company, id).await? {
        Some(upload) if upload.is_from_outside(visit.person) => Ok((
            Sender {
                company: visit.company,
                user: upload.user_id,
            },
            upload,
        )),
        _ => laravel::abort!(404),
    }
}

pub async fn upload_status(
    user: Authenticated<User>,
    storage: Section<Storage>,
    Params((company, upload)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Json<Value>> {
    let visit = portal::require(user.id, company).await?;
    let (_, upload) = own(&visit, upload).await?;
    Ok(Json(uploads::standing(&storage, &upload).await?))
}

pub async fn sign_parts(
    user: Authenticated<User>,
    storage: Section<Storage>,
    Params((company, upload)): Params<(Ulid, Ulid)>,
    Valid(form): Valid<SignParts>,
) -> laravel::Result<Json<Value>> {
    let visit = portal::require(user.id, company).await?;
    let (_, upload) = own(&visit, upload).await?;
    uploads::addresses(&storage, &upload, &form).await
}

pub async fn complete(
    user: Authenticated<User>,
    storage: Section<Storage>,
    Params((company, upload)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Json<Value>> {
    let visit = portal::require(user.id, company).await?;
    let (sender, upload) = own(&visit, upload).await?;
    uploads::finish(sender, &storage, upload.id).await
}

pub async fn abort(
    user: Authenticated<User>,
    storage: Section<Storage>,
    Params((company, upload)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Json<Value>> {
    let visit = portal::require(user.id, company).await?;
    let (sender, upload) = own(&visit, upload).await?;
    uploads::stop(sender, &storage, upload.id).await
}

/// The people outside the company, for its admins.
pub async fn people(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let people = tenancy::within(access.company, async |tx| portal::list(tx).await).await?;
    Ok(inertia::render(
        "people/Outside",
        props! { people => people, days => invitations::DAYS },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewOutside {
    #[validate(required, max_length(255))]
    name: String,
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    email: String,
}

fn list() -> Redirect {
    Redirect::to("/people/outside")
}

pub async fn invite(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<NewOutside>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    let (email, name) = (form.email.trim(), form.name.trim());
    portal::invite(&reentered, access.company, &user, email, name).await?;
    inertia::flash("status", format!("Invitation sent to {email}."))?;
    Ok(list())
}

pub async fn invite_again(
    user: Authenticated<User>,
    session: Session,
    Params(person): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    portal::invite_again(&reentered, access.company, &user, person).await?;
    inertia::flash("status", "Sent again. The link before it no longer works.")?;
    Ok(list())
}

pub async fn end(
    user: Authenticated<User>,
    session: Session,
    Params(person): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    portal::end(access.company, user.id, person).await?;
    inertia::flash("status", "Access ended. They can open nothing any more.")?;
    Ok(list())
}

#[laravel::input]
#[validate(authenticated)]
pub struct Opening {
    #[serde(default)]
    #[validate(max_length(26))]
    person: Option<String>,
    #[validate(required, one_of("look", "download"))]
    may: String,
}

/// The Access tab of a Folder.
fn tab(folder: Ulid) -> Redirect {
    super::folders::settings_of(folder)
}

pub async fn open_folder(
    user: Authenticated<User>,
    session: Session,
    Params(folder): Params<Ulid>,
    Valid(form): Valid<Opening>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let reentered = reentry::require(&session)?;
    let downloads = form.may == "download";
    if downloads && !access.abilities.has(Ability::Download) {
        invalid!(may => portal::NO_DOWNLOAD);
    }
    let person = form
        .person
        .as_deref()
        .and_then(|id| id.trim().parse::<Ulid>().ok());
    portal::open_folder(
        &reentered,
        access.company,
        user.id,
        folder,
        person,
        downloads,
    )
    .await?;
    inertia::flash("status", "Folder opened to someone outside the company.")?;
    Ok(tab(folder))
}

pub async fn close_folder(
    user: Authenticated<User>,
    session: Session,
    Params((folder, person)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    portal::close_folder(access.company, user.id, folder, person).await?;
    inertia::flash("status", "Folder closed to them.")?;
    Ok(tab(folder))
}
