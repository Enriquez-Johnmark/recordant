//! Guest upload links (W12.3, D-254): the page where people make and end
//! theirs, and what whoever has one sees, without an account.
//! `src/upload_links.rs` decides what works; here a link that does not is one
//! page, whatever the reason.

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::crypt;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::{self, Ulid};
use serde_json::{Value, json};

use crate::abilities::{self, Ability};
use crate::http::handlers::uploads::{self, GuestParts, GuestUpload, Sender, Upload};
use crate::models::User;
use crate::storage::Storage;
use crate::upload_links::{self, Opened, Typed};

/// A new link, kept encrypted in the session for the one page view that
/// shows it, as a share link is.
const NEW_LINK: &str = "upload_links.new_link";
/// The number made up for this browser, which says nothing of whoever uses it.
const BROWSER: &str = "upload_links.browser";
/// The link this browser was done with.
const DONE: &str = "upload_links.done";
const PAGE: &str = "/upload-links";

pub async fn index(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let admin = access.abilities.has(Ability::Admin);
    let page = upload_links::list(access.company, user.id, admin).await?;
    let new = session.get::<String>(NEW_LINK);
    session.forget(NEW_LINK);
    let new = new.and_then(|kept| crypt::decrypt::<String>(&kept).ok());
    Ok(inertia::render(
        "upload-links/Index",
        props! { page => page, everyone => admin, new_link => new },
    ))
}

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<Typed>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let link = upload_links::make(access.company, user.id, &form).await?;
    session.put(NEW_LINK, crypt::encrypt(&link)?);
    Ok(Redirect::to(PAGE))
}

pub async fn end(
    user: Authenticated<User>,
    session: Session,
    Params(link): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let admin = access.abilities.has(Ability::Admin);
    upload_links::end(access.company, user.id, admin, link).await?;
    inertia::flash("status", "Link ended. It takes no file any more.")?;
    Ok(Redirect::to(PAGE))
}

/// The number of this browser, made up when it has none.
fn numbered(session: &Session) -> String {
    session.get::<String>(BROWSER).unwrap_or_else(|| {
        let browser = str::random(40);
        session.put(BROWSER, browser.clone());
        browser
    })
}

/// The link of `token` in this browser, if it works here.
async fn opened(session: &Session, token: &str) -> laravel::Result<Option<Opened>> {
    let browser = session.get::<String>(BROWSER);
    upload_links::open(token, browser.as_deref()).await
}

/// The same for what a page sends, which has nothing to say.
async fn ready(session: &Session, token: &str) -> laravel::Result<Opened> {
    match opened(session, token).await? {
        Some(link) => Ok(link),
        None => laravel::abort!(404),
    }
}

/// Nothing here is for a search engine.
fn page(state: &str, link: Option<upload_links::Shown>) -> Page {
    inertia::render("shared/Send", props! { state => state, link => link })
        .with_header("x-robots-tag", "noindex, nofollow")
}

/// The page of a link. Looking takes nothing: programs that check the links
/// of a message open them too.
pub async fn show(session: Session, Params(token): Params<String>) -> laravel::Result<Page> {
    if let Some(link) = opened(&session, &token).await?
        && let Some(shown) = link.shown().await?
    {
        // Before the first file, so that two begun at once have the same.
        numbered(&session);
        return Ok(page("open", Some(shown)));
    }
    if session.get::<String>(DONE) == Some(token) {
        return Ok(page("done", None));
    }
    Ok(page("gone", None).with_status(404))
}

/// Begin a file. The first one takes the link for this browser.
pub async fn send(
    session: Session,
    storage: Section<Storage>,
    Params(token): Params<String>,
    Valid(form): Valid<GuestUpload>,
) -> laravel::Result<Json<Value>> {
    let link = ready(&session, &token).await?;
    let browser = numbered(&session);
    uploads::begin_through(&link, &browser, &storage, form).await
}

/// A file this browser sends through the link, and in whose name.
async fn own(link: &Opened, id: Ulid) -> laravel::Result<(Sender, Upload)> {
    match Upload::find(link.company, id).await? {
        Some(upload) if link.taken && upload.is_through(link.id) => Ok((
            Sender {
                company: link.company,
                user: link.maker,
            },
            upload,
        )),
        _ => laravel::abort!(404),
    }
}

/// What they are told of a file: that it is on its way, or here. Not what
/// became of it.
fn told(mut standing: Value) -> Json<Value> {
    if standing["status"] != "uploading" && standing["status"] != "aborted" {
        standing["status"] = json!("quarantined");
    }
    Json(standing)
}

pub async fn upload_status(
    session: Session,
    storage: Section<Storage>,
    Params((token, upload)): Params<(String, Ulid)>,
) -> laravel::Result<Json<Value>> {
    let link = ready(&session, &token).await?;
    let (_, upload) = own(&link, upload).await?;
    Ok(told(uploads::standing(&storage, &upload).await?))
}

pub async fn sign_parts(
    session: Session,
    storage: Section<Storage>,
    Params((token, upload)): Params<(String, Ulid)>,
    Valid(form): Valid<GuestParts>,
) -> laravel::Result<Json<Value>> {
    let link = ready(&session, &token).await?;
    let (_, upload) = own(&link, upload).await?;
    uploads::addresses_through(&storage, &upload, form).await
}

pub async fn complete(
    session: Session,
    storage: Section<Storage>,
    Params((token, upload)): Params<(String, Ulid)>,
) -> laravel::Result<Json<Value>> {
    let link = ready(&session, &token).await?;
    let (sender, upload) = own(&link, upload).await?;
    let Json(standing) = uploads::finish(sender, &storage, upload.id).await?;
    Ok(told(standing))
}

pub async fn abort(
    session: Session,
    storage: Section<Storage>,
    Params((token, upload)): Params<(String, Ulid)>,
) -> laravel::Result<Json<Value>> {
    let link = ready(&session, &token).await?;
    let (sender, upload) = own(&link, upload).await?;
    let Json(standing) = uploads::stop(sender, &storage, upload.id).await?;
    Ok(told(standing))
}

/// They are done, which ends the link.
pub async fn finish(session: Session, Params(token): Params<String>) -> laravel::Result<Redirect> {
    if let Some(link) = opened(&session, &token).await?
        && link.taken
    {
        link.finish().await?;
        session.put(DONE, token.clone());
    }
    Ok(Redirect::to(format!("/send/{token}")))
}
