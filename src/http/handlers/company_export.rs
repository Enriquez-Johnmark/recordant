//! The Export page (W9.6, D-212): an admin whose role has `export` too makes
//! an export of every record of the company, and fetches it. 403 for anyone
//! else; asking and fetching each take a password re-entry (W1.9).

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::http::{Download, IntoResponse, Request, Response};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;

use crate::abilities::{self, Ability};
use crate::activity::Origin;
use crate::exports::{self, DAYS};
use crate::models::User;
use crate::storage::Storage;
use crate::{reentry, usage};

/// The company of `user`, who may export all of it.
async fn company(session: &Session, user: i64) -> laravel::Result<Ulid> {
    let access = abilities::require(session, user, Ability::Admin).await?;
    access
        .abilities
        .require(Ability::Export, user, access.company)
        .await?;
    Ok(access.company)
}

pub async fn show(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let company = company(&session, user.id).await?;
    Ok(inertia::render(
        "company-export/Index",
        props! {
            exports => exports::latest(company, user.id).await?,
            stored_bytes => usage::of(company).await?.stored_bytes,
            days => DAYS,
        },
    ))
}

pub async fn store(user: Authenticated<User>, session: Session) -> laravel::Result<Redirect> {
    let company = company(&session, user.id).await?;
    let reentered = reentry::require(&session)?;
    exports::ask(&reentered, company, user.id).await?;
    inertia::flash(
        "status",
        "We're making the export. You'll get an email when it's ready.",
    )?;
    Ok(Redirect::to("/company-export"))
}

/// Before a download: the browser can't ask for a password in the middle of
/// one.
pub async fn open(
    user: Authenticated<User>,
    session: Session,
    Params(export): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let company = company(&session, user.id).await?;
    let reentered = reentry::require(&session)?;
    exports::open(&reentered, &session, company, user.id, export).await?;
    Ok(Redirect::to("/company-export"))
}

pub async fn download(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Params(export): Params<Ulid>,
    request: Request,
) -> laravel::Result<Response> {
    let company = company(&session, user.id).await?;
    let origin = Origin::of(&request);
    let start = request.header("range").and_then(from_byte).unwrap_or(0);
    let of = (company, user.id, export);
    let file = exports::fetch(&storage, &session, of, start, &origin).await?;
    let (start, size) = (file.start, file.size);
    let answer = Download::try_stream(file.name, file.content)
        .content_type("application/zip")
        .with_header("content-length", (size - start).to_string())
        .with_header("accept-ranges", "bytes")
        // What it holds never changes, so a browser may go on where it was.
        .with_header("etag", format!("\"{export}\""))
        .with_header("x-content-type-options", "nosniff");
    if start == 0 {
        return Ok(answer.into_response());
    }
    let range = format!("bytes {start}-{}/{size}", size - 1);
    Ok((
        StatusCode::PARTIAL_CONTENT,
        answer.with_header("content-range", range),
    )
        .into_response())
}

/// The byte a browser goes on from: "bytes=1000-". Anything else gets all.
fn from_byte(range: &str) -> Option<i64> {
    range
        .strip_prefix("bytes=")?
        .strip_suffix('-')?
        .parse()
        .ok()
        .filter(|start| *start > 0)
}
