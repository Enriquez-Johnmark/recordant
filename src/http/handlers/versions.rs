//! Version states (W2.2, D-150): marking a Version Official, which also
//! restores a Superseded or Withdrawn one, and withdrawing the Official with
//! a reason. Both need Manage on the Document's Folder. A Version's revision
//! label and issue status (W2.6, D-157) need Contribute for a Draft and
//! Manage for any other. Each is done on the Document page and returns to it
//! (W2.13, D-158).
//!
//! Downloading one (W3.6, D-192) needs the `download` ability and View. Its
//! evidence pack (W11.5, D-214) needs Manage, `download` and `export`.

use bytes::Bytes;
use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::hash::Password;
use laravel::http::Download;
use laravel::inertia;
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::stream::Stream;
use laravel::validation::{Sometimes, ValidRequest, invalid};

use crate::abilities::{self, Ability};
use crate::activity::{Origin, Reader};
use crate::models::User;
use crate::serving::{self, Given};
use crate::storage::Storage;
use crate::unlocking::{self, Sealing};
use crate::{evidence, fact_proposals, reading, reentry, searchable, versions};

/// What a withdrawal without a reason is told.
pub const REASON_NEEDED: &str = "Say why this Version is withdrawn.";

#[laravel::input]
#[validate(authenticated)]
pub struct Marking {
    #[serde(default)]
    #[validate(max_length(1000))]
    note: Option<String>,
    /// Why it becomes Official without the approval its type asks for
    /// (W10.1, D-233).
    #[serde(default)]
    #[validate(max_length(1000))]
    reason: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct Withdrawal {
    #[serde(default)]
    #[validate(max_length(1000))]
    reason: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    note: Option<String>,
}

pub async fn mark_official(
    user: Authenticated<User>,
    session: Session,
    Params(version): Params<Ulid>,
    Valid(form): Valid<Marking>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let (company, note) = (access.company, form.note.as_deref());
    let document = match form.reason.as_deref() {
        Some(reason) => versions::mark_unapproved(company, user.id, version, note, reason).await?,
        None => versions::mark_official(company, user.id, version, note).await?,
    };
    // It is Official whether or not AI can look for its Facts (W14.14).
    if let Err(error) = fact_proposals::read_official(company, user.id, document).await {
        laravel::report(error);
    }
    inertia::flash("status", "Version marked Official.")?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

pub async fn withdraw(
    user: Authenticated<User>,
    session: Session,
    Params(version): Params<Ulid>,
    Valid(form): Valid<Withdrawal>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    // The default middleware trims what was typed and makes a blank none.
    let Some(reason) = form.reason.as_deref() else {
        invalid!(reason => REASON_NEEDED);
    };
    let note = form.note.as_deref();
    let document = versions::withdraw(access.company, user.id, version, reason, note).await?;
    inertia::flash("status", "Version withdrawn.")?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

/// A label the form leaves out stays; one it sends blank is cleared.
#[laravel::input]
#[validate(authenticated)]
pub struct Labelling {
    #[validate(max_length(50))]
    revision_label: Sometimes<Option<String>>,
    #[validate(max_length(100))]
    issue_status: Sometimes<Option<String>>,
}

pub async fn label(
    user: Authenticated<User>,
    session: Session,
    Params(version): Params<Ulid>,
    Valid(form): Valid<Labelling>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let labels = versions::SentLabels {
        revision_label: form.revision_label.present().map(Option::as_deref),
        issue_status: form.issue_status.present().map(Option::as_deref),
    };
    let document = versions::label(access.company, user.id, version, labels).await?;
    inertia::flash("status", "Version labels saved.")?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

/// Have the text of a Version read again (W4.3, D-203): an admin who manages
/// the Folder.
pub async fn read_again(
    user: Authenticated<User>,
    session: Session,
    Params(version): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let document = reading::read_again(access.company, user.id, version).await?;
    inertia::flash(
        "status",
        "The text is being read again. This can take a while.",
    )?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

/// The Original file of a Version, unchanged. The browser saves it and never
/// opens it as a page of ours, whatever it holds: `attachment`, the kind we
/// found in it and not the one it may look like, and no rights if it is
/// opened after all (D-103).
pub async fn download(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Params((document, number)): Params<(Ulid, i32)>,
    request: Request,
) -> laravel::Result<Download> {
    let access = abilities::require(&session, user.id, Ability::Download).await?;
    let origin = Origin::of(&request);
    let version = (document, number);
    let file = serving::original(&storage, access.company, user.id, version, &origin).await?;
    Ok(saved(file))
}

/// Have a searchable copy made of a Version (W9.5, D-213). For whoever may
/// download it: that is what it is for.
pub async fn make_copy(
    user: Authenticated<User>,
    session: Session,
    Params((document, number)): Params<(Ulid, i32)>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Download).await?;
    searchable::ask(access.company, user.id, (document, number)).await?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

pub async fn download_copy(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Params((document, number)): Params<(Ulid, i32)>,
    request: Request,
) -> laravel::Result<Download> {
    let access = abilities::require(&session, user.id, Ability::Download).await?;
    let origin = Origin::of(&request);
    let version = (document, number);
    let file =
        serving::searchable_copy(&storage, access.company, user.id, version, &origin).await?;
    Ok(saved(file))
}

/// The password of a file, given once (W14.7, D-219). In a `Password`, so
/// that it is never flashed or logged.
#[laravel::input]
#[validate(authenticated)]
pub struct Unlock {
    #[validate(required)]
    password: Password,
}

/// Have a file that opens only with a password unlocked. For whoever changes
/// the Document and downloads: they could do the same on their own computer.
pub async fn unlock(
    user: Authenticated<User>,
    session: Session,
    sealing: Section<Sealing>,
    Params((document, number)): Params<(Ulid, i32)>,
    form: ValidRequest<Unlock>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Download).await?;
    let version = (document, number);
    unlocking::ask(&sealing, access.company, user.id, version, &form.password).await?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

/// Take the unlocked copy away again.
pub async fn lock_again(
    user: Authenticated<User>,
    session: Session,
    Params((document, number)): Params<(Ulid, i32)>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Download).await?;
    unlocking::remove(access.company, user.id, (document, number)).await?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

pub async fn download_unlocked(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Params((document, number)): Params<(Ulid, i32)>,
    request: Request,
) -> laravel::Result<Download> {
    let access = abilities::require(&session, user.id, Ability::Download).await?;
    let origin = Origin::of(&request);
    let version = (document, number);
    let file = serving::unlocked_copy(&storage, access.company, user.id, version, &origin).await?;
    Ok(saved(file))
}

/// Before the evidence pack is downloaded (W11.5, D-214): their password.
pub async fn open_pack(
    user: Authenticated<User>,
    session: Session,
    Params((document, number)): Params<(Ulid, i32)>,
) -> laravel::Result<Redirect> {
    let reader = pack_maker(&session, user.id).await?;
    let reentered = reentry::require(&session)?;
    let whose = (reader.0, user.id);
    evidence::open(&reentered, &session, whose, (document, number)).await?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

pub async fn download_pack(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Params((document, number)): Params<(Ulid, i32)>,
    request: Request,
) -> laravel::Result<Download> {
    let reader = pack_maker(&session, user.id).await?;
    let origin = Origin::of(&request);
    let (name, content) =
        evidence::give(&storage, &session, reader, (document, number), &origin).await?;
    // How long it is shows only at its end.
    Ok(Download::try_stream(name, content)
        .content_type("application/zip")
        .with_header("x-content-type-options", "nosniff"))
}

/// Whoever makes an evidence pack takes the file and the Activity log along,
/// so their role downloads and exports.
async fn pack_maker(session: &Session, user: i64) -> laravel::Result<(Ulid, Reader)> {
    let access = abilities::require(session, user, Ability::Download).await?;
    let abilities = access.abilities;
    abilities
        .require(Ability::Export, user, access.company)
        .await?;
    Ok((access.company, Reader { user, abilities }))
}

/// `file` as an answer that the browser saves.
pub(super) fn saved(
    file: Given<impl Stream<Item = laravel::Result<Bytes>> + Send + 'static>,
) -> Download {
    Download::try_stream(file.name, file.content)
        .content_type(file.media_type)
        .with_header("content-length", file.size.to_string())
        .with_header("x-content-type-options", "nosniff")
        .with_header("content-security-policy", "sandbox; default-src 'none'")
}

/// What is shown of one page of a Version: a picture, or the text of a file
/// that is one (W3.6). The browser is told not to take it for anything else.
pub async fn page(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Params((document, number, page)): Params<(Ulid, i32, i32)>,
    request: Request,
) -> laravel::Result<Response> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let origin = Origin::of(&request);
    let version = (document, number);
    Ok(shown(
        serving::page(&storage, access.company, user.id, version, page, &origin).await?,
    ))
}

/// A page as the browser gets it.
pub(super) fn shown(page: serving::Page) -> Response {
    page.content
        .with_header("content-type", page.media_type)
        .with_header("x-content-type-options", "nosniff")
        .with_header("content-security-policy", "sandbox; default-src 'none'")
}
