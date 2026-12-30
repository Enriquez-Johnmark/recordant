//! Resumable uploads straight from the browser to quarantine storage.
//!
//! 1. `start` opens an S3 multipart upload and records it.
//! 2. `sign_parts` returns short-lived URLs; the browser PUTs each part
//!    directly to storage, so file bytes never pass through this server.
//! 3. `status` lists the parts storage already holds, so an interrupted
//!    upload carries on where it stopped (after a refresh or a lost signal).
//! 4. `complete` assembles the parts from storage's own list (the browser's
//!    claims are not trusted) and queues the scan on the separate worker.
//!
//! An upload is for the Inbox, or, started with `start_version`, a new
//! Version of a filed Document (W2.13, D-158), which needs Contribute on its
//! Folder now and again when the checks are done (`jobs::ScanUpload`). Started
//! on a Contact's or a Project's page (W6.4, D-180), it is filed directly in
//! the Folder it names, under the same rule (`src/attaching.rs`).

use aws_sdk_s3::error::{ProvideErrorMetadata, SdkError};
use aws_sdk_s3::presigning::PresigningConfig;
use aws_sdk_s3::types::{CompletedMultipartUpload, CompletedPart};
use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::db::{self, Transaction};
use laravel::inertia;
use laravel::prelude::*;
use laravel::str::{self, Ulid};
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::{Value, json};

use crate::abilities::{self, Ability};
use crate::access::{self, Level};
use crate::attaching::{self, Place};
use crate::captures::{Capture, Channel};
use crate::jobs::ScanUpload;
use crate::links::{Chosen, To};
use crate::models::User;
use crate::portal::Visit;
use crate::put_aside;
use crate::quarantine::{self, Decision};
use crate::storage::{Folder, PART_URL_LIFETIME, Storage, s3_error};
use crate::{contacts, imports, projects, reentry, requests, tenancy, upload_links};

/// How many uploads one person may have begun and not finished (D-191), so
/// that nobody fills storage with parts.
const MOST_UNFINISHED: i64 = 50;

const GONE: &str = "Storage no longer has this file. Send it again.";

#[laravel::input]
#[validate(authenticated)]
pub struct StartUpload {
    #[validate(required, max_length(255))]
    filename: String,
    #[validate(required, max_length(127))]
    mime_type: String,
    #[validate(min_value(1).message("This file is empty."))]
    size: i64,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SignParts {
    parts: Vec<i32>,
}

#[derive(db::FromRow)]
pub struct Upload {
    pub id: Ulid,
    pub user_id: i64,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub part_size: i64,
    pub storage_key: String,
    pub s3_upload_id: String,
    pub status: String,
    /// The Document it is a new Version of, if it is one.
    pub for_document_id: Option<Ulid>,
    /// The hash of what an earlier check found (W3.3).
    pub sha256: Option<String>,
    /// An admin accepted that it cannot be checked completely.
    pub accepted: bool,
    /// Our staff let it through, though the scanner calls it a virus.
    pub released: bool,
    channel: Option<String>,
    sent_from: Option<String>,
}

/// A new Version its uploader waits for on the Document page, or one refused
/// lately (W2.13).
#[derive(db::FromRow, Serialize)]
pub struct Arriving {
    id: Ulid,
    filename: String,
    /// `quarantined` while it is checked, `held` while an admin decides about
    /// it (W3.3), or `rejected`; for a file attached to a Contact or Project,
    /// `inbox` or `same_file` when it waits in the Inbox instead.
    pub(super) status: String,
    /// The Document it became.
    #[serde(skip)]
    pub(super) document_id: Option<Ulid>,
    /// Why it is held or was refused.
    reject_reason: Option<String>,
    /// Its check takes longer than usual.
    slow: bool,
}

/// `user`'s own uploads of a new Version of `document` that are being
/// checked, and those refused in the last day; the Inbox keeps the refused
/// ones.
///
/// # Errors
///
/// Returns the query's error.
pub async fn arriving(
    tx: &mut Transaction<'_>,
    user: i64,
    document: Ulid,
) -> laravel::Result<Vec<Arriving>> {
    db::query!(
        tx,
        "SELECT id, document_id, filename, status, reject_reason,
                status = 'quarantined' AND updated_at < now() - interval '15 minutes' AS slow
         FROM uploads
         WHERE for_document_id = {document} AND user_id = {user}
           AND (status IN ('quarantined', 'held') OR (status = 'rejected' AND updated_at > now() - interval '1 day'))
         ORDER BY created_at, id"
    )
    .select_as::<Arriving>()
    .await
}

/// The Document an upload became, wherever it is now, and why it was held or
/// refused.
pub(super) async fn became(
    tx: &mut Transaction<'_>,
    upload: Ulid,
) -> laravel::Result<(Option<Ulid>, Option<String>)> {
    let row = db::query!(
        tx,
        "SELECT document_id, reject_reason FROM uploads WHERE id = {upload}"
    )
    .select_one_as::<(Option<Ulid>, Option<String>)>()
    .await?;
    Ok(row.unwrap_or_default())
}

impl Upload {
    /// How many bytes `part` has: the last one has what is left.
    fn part_bytes(&self, part: i32) -> i64 {
        self.part_size
            .min(self.size_bytes - i64::from(part - 1) * self.part_size)
    }

    pub fn part_count(&self) -> i32 {
        i32::try_from((self.size_bytes + self.part_size - 1) / self.part_size).unwrap_or(i32::MAX)
    }

    /// Load an upload of `company` by id.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn find(company: Ulid, id: Ulid) -> laravel::Result<Option<Upload>> {
        tenancy::within(company, async |tx| Self::found(tx, id).await).await
    }

    /// The same, inside the company's transaction.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn found(tx: &mut Transaction<'_>, id: Ulid) -> laravel::Result<Option<Upload>> {
        db::query!(
            tx,
            "SELECT id, user_id, filename, mime_type, size_bytes, part_size,
                    storage_key, s3_upload_id, status, for_document_id, sha256,
                    accepted_by IS NOT NULL AS accepted, released_at IS NOT NULL AS released,
                    channel, sent_from
             FROM uploads WHERE id = {id}"
        )
        .select_one_as::<Upload>()
        .await
    }

    /// Whether `person`, outside the company, sent it in its portal (W12.2).
    pub(super) fn is_from_outside(&self, person: Ulid) -> bool {
        self.channel.as_deref() == Some(Channel::Portal.name())
            && self.sent_from.as_deref() == Some(person.to_string().as_str())
    }

    /// Whether it is sent through the upload link `link` (W12.3).
    pub(super) fn is_through(&self, link: Ulid) -> bool {
        self.channel.as_deref() == Some(Channel::Link.name())
            && self.sent_from.as_deref() == Some(link.to_string().as_str())
    }

    /// How it arrived (W3.7).
    #[must_use]
    pub fn capture(&self) -> Option<Capture> {
        Capture::from_stored(self.channel.clone(), self.sent_from.clone())
    }
}

/// Whose uploads a request is about: someone at work in a company, here or
/// through a connection of theirs (W15.1).
#[derive(Clone, Copy, Debug)]
pub(super) struct Sender {
    pub company: Ulid,
    pub user: i64,
}

impl Sender {
    async fn of(user: &User, session: &Session) -> laravel::Result<Self> {
        let access = abilities::require(session, user.id, Ability::Use).await?;
        Ok(Self {
            company: access.company,
            user: user.id,
        })
    }

    /// Their own upload, or 404.
    pub(super) async fn own(self, id: Ulid) -> laravel::Result<Upload> {
        match Upload::find(self.company, id).await? {
            Some(upload) if upload.user_id == self.user => Ok(upload),
            _ => laravel::abort!(404),
        }
    }
}

/// Whether storage says it has no such upload: assembled already, or dropped.
fn no_such_upload<E: ProvideErrorMetadata, R>(error: &SdkError<E, R>) -> bool {
    error.as_service_error().and_then(E::code) == Some("NoSuchUpload")
}

/// Whether storage has assembled the parts into the whole file.
async fn assembled(storage: &Storage, upload: &Upload) -> laravel::Result<bool> {
    // Asked of the list: the web app's key may not open a file (W3.1).
    let named = storage
        .quarantine()?
        .list_objects_v2()
        .bucket(&storage.quarantine_bucket)
        .prefix(&upload.storage_key)
        .send()
        .await
        .map_err(s3_error)?;
    Ok(named.contents().iter().any(|file| {
        file.key() == Some(upload.storage_key.as_str()) && file.size() == Some(upload.size_bytes)
    }))
}

/// Every part storage holds for this upload: (part number, etag, size). None
/// when it knows of no such upload any more.
async fn stored_parts(
    storage: &Storage,
    upload: &Upload,
) -> laravel::Result<Option<Vec<(i32, String, i64)>>> {
    let client = storage.quarantine()?;
    let mut parts = Vec::new();
    let mut marker: Option<String> = None;

    loop {
        let page = client
            .list_parts()
            .bucket(&storage.quarantine_bucket)
            .key(&upload.storage_key)
            .upload_id(&upload.s3_upload_id)
            .set_part_number_marker(marker.clone())
            .send()
            .await;
        let page = match page {
            Err(error) if no_such_upload(&error) => return Ok(None),
            page => page.map_err(s3_error)?,
        };

        for part in page.parts() {
            if let (Some(number), Some(etag)) = (part.part_number(), part.e_tag()) {
                parts.push((number, etag.to_owned(), part.size().unwrap_or_default()));
            }
        }

        match (page.is_truncated(), page.next_part_number_marker()) {
            (Some(true), Some(next)) => marker = Some(next.to_owned()),
            _ => break,
        }
    }

    parts.sort_by_key(|(number, _, _)| *number);
    Ok(Some(parts))
}

pub async fn start(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Valid(form): Valid<StartUpload>,
) -> laravel::Result<Json<Value>> {
    begin(Sender::of(&user, &session).await?, &storage, &form).await
}

/// Begin an upload for the Inbox.
pub(super) async fn begin(
    by: Sender,
    storage: &Storage,
    form: &StartUpload,
) -> laravel::Result<Json<Value>> {
    open(by.company, by.user, storage, form, For::Inbox).await
}

/// Start sending a new Version of a filed Document (W2.13, D-158).
pub async fn start_version(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Params(document): Params<Ulid>,
    Valid(form): Valid<StartUpload>,
) -> laravel::Result<Json<Value>> {
    begin_version(
        Sender::of(&user, &session).await?,
        &storage,
        document,
        &form,
    )
    .await
}

/// Begin an upload of a new Version of `document`.
pub(super) async fn begin_version(
    by: Sender,
    storage: &Storage,
    document: Ulid,
    form: &StartUpload,
) -> laravel::Result<Json<Value>> {
    access::within(by.company, by.user, async |tx, gate| {
        gate.document(tx, document, Level::Contribute).await
    })
    .await?;
    open(by.company, by.user, storage, form, For::Document(document)).await
}

/// A file to attach, and where it is filed: an id that is none of the
/// company's is told so as one that does not fit.
#[laravel::input]
#[validate(authenticated)]
pub struct Attached {
    #[validate(required, max_length(255))]
    filename: String,
    #[validate(required, max_length(127))]
    mime_type: String,
    #[validate(min_value(1).message("This file is empty."))]
    size: i64,
    #[serde(default)]
    #[validate(max_length(26))]
    document_type: Option<String>,
    #[serde(default)]
    #[validate(max_length(26))]
    folder: Option<String>,
    #[serde(default)]
    #[validate(max_length(26))]
    link_type: Option<String>,
    /// The request it is for (W10.3).
    #[serde(default)]
    #[validate(max_length(26))]
    request: Option<String>,
}

/// Start attaching a file to a Contact (W6.4, D-180).
pub async fn start_for_contact(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Params(contact): Params<Ulid>,
    Valid(form): Valid<Attached>,
) -> laravel::Result<Json<Value>> {
    attach(
        Sender::of(&user, &session).await?,
        &storage,
        (To::Contact, contact),
        form,
    )
    .await
}

/// Start attaching a file to a Project (W6.4, D-180).
pub async fn start_for_project(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Params(project): Params<Ulid>,
    Valid(form): Valid<Attached>,
) -> laravel::Result<Json<Value>> {
    attach(
        Sender::of(&user, &session).await?,
        &storage,
        (To::Project, project),
        form,
    )
    .await
}

/// Begin an upload that is filed for `record` once it was checked.
pub(super) async fn attach(
    Sender { company, user }: Sender,
    storage: &Storage,
    (to, record): (To, Ulid),
    form: Attached,
) -> laravel::Result<Json<Value>> {
    let id = |typed: Option<String>| typed.and_then(|typed| typed.trim().parse().ok());
    let place = Place {
        document_type: id(form.document_type),
        folder: id(form.folder),
        link: Some(Chosen {
            to,
            id: Some(record.to_string()),
            link_type: form.link_type,
        }),
        request: id(form.request),
    };
    tenancy::within(company, async |tx| {
        // Another company's, or a deleted one, is not there.
        match to {
            To::Contact => drop(contacts::find(tx, record, false).await?),
            To::Project => drop(projects::find(tx, record).await?),
        }
        attaching::check(tx, user, &place).await
    })
    .await?;
    let file = StartUpload {
        filename: form.filename,
        mime_type: form.mime_type,
        size: form.size,
    };
    open(company, user, storage, &file, For::Place(&place)).await
}

/// Start sending file `number` of an import (W15.4, D-220), which knows its
/// name.
pub async fn start_for_import(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Params((import, number)): Params<(Ulid, i64)>,
    Valid(form): Valid<StartUpload>,
) -> laravel::Result<Json<Value>> {
    let company = abilities::require(&session, user.id, Ability::Admin)
        .await?
        .company;
    let of = (import, number);
    let filename = tenancy::within(company, async |tx| {
        imports::named(tx, user.id, of, form.size).await
    })
    .await?;
    let file = StartUpload { filename, ..form };
    open(company, user.id, &storage, &file, For::Import(of)).await
}

/// Begin an upload that answers `request`, which someone outside the company
/// was asked for (W12.2, D-250).
pub(super) async fn begin_answer(
    visit: &Visit,
    storage: &Storage,
    request: Ulid,
    form: &StartUpload,
) -> laravel::Result<Json<Value>> {
    let asked_by = tenancy::within(visit.company, async |tx| {
        requests::may_answer(tx, visit.person, request).await
    })
    .await?;
    let goes = For::Request(request, visit.person);
    open(visit.company, asked_by, storage, form, goes).await
}

/// A file as someone without an account sends it (W12.3).
#[laravel::input]
#[validate(anyone)]
pub struct GuestUpload {
    #[validate(required, max_length(255))]
    filename: String,
    #[validate(required, max_length(127))]
    mime_type: String,
    #[validate(min_value(1).message("This file is empty."))]
    size: i64,
}

#[laravel::input]
#[validate(anyone)]
pub struct GuestParts {
    parts: Vec<i32>,
}

/// Begin a file that someone sends through `link` with the browser whose
/// number is `browser`, in the name of whoever made the link (W12.3).
pub(super) async fn begin_through(
    link: &upload_links::Opened,
    browser: &str,
    storage: &Storage,
    form: GuestUpload,
) -> laravel::Result<Json<Value>> {
    if form.size > link.most_bytes {
        invalid!(size => format!("This file is too large. A file can be up to {} MB.", link.most_bytes / 1_048_576));
    }
    let form = StartUpload {
        filename: form.filename,
        mime_type: form.mime_type,
        size: form.size,
    };
    let goes = For::Link(link, browser);
    open(link.company, link.maker, storage, &form, goes).await
}

/// Where the parts go that `form` asks for.
pub(super) async fn addresses_through(
    storage: &Storage,
    upload: &Upload,
    form: GuestParts,
) -> laravel::Result<Json<Value>> {
    addresses(storage, upload, &SignParts { parts: form.parts }).await
}

/// What an upload is for.
enum For<'a> {
    Inbox,
    /// A new Version of this Document.
    Document(Ulid),
    /// To be filed here directly.
    Place(&'a Place),
    /// A file of an import, by its number.
    Import((Ulid, i64)),
    /// What someone outside the company was asked for, and who they are
    /// (W12.2): it is sent in the name of whoever asked.
    Request(Ulid, Ulid),
    /// The Inbox of whoever made this upload link, from the browser with this
    /// number (W12.3).
    Link(&'a upload_links::Opened, &'a str),
}

async fn open(
    company: Ulid,
    user: i64,
    storage: &Storage,
    form: &StartUpload,
    goes: For<'_>,
) -> laravel::Result<Json<Value>> {
    if form.size > storage.max_size() {
        invalid!(size => format!("This file is too large. A file can be up to {}.", storage.max_size_said()));
    }
    let part_size = storage.part_size();
    let id = str::ulid();
    // Storage keeps the parts of an unfinished upload for 7 days (D-188). Two
    // requests at once may pass a little over the limit, which harms nothing.
    let (folder, unfinished) = tenancy::within(company, async |tx| {
        let unfinished: Option<i64> = db::query!(
            tx,
            "SELECT count(*) FROM uploads
             WHERE user_id = {user} AND status = 'uploading' AND document_id IS NULL
               AND coalesce(channel, '') NOT IN ('portal', 'link')
               AND created_at > now() - interval '7 days'"
        )
        .scalar()
        .await?;
        Ok((Folder::of(tx, company).await?, unfinished))
    })
    .await?;
    if unfinished.unwrap_or(0) >= MOST_UNFINISHED {
        invalid!(size => "Too many of your uploads are not finished. Finish or stop one first.");
    }
    let key = folder.new_upload();

    let created = storage
        .quarantine()?
        .create_multipart_upload()
        .bucket(&storage.quarantine_bucket)
        .key(&key)
        .send()
        .await
        .map_err(s3_error)?;
    let s3_upload_id = created
        .upload_id()
        .ok_or_else(|| laravel::Error::msg("storage returned no upload id"))?
        .to_owned();

    let capture = match goes {
        For::Import(_) => Capture::now(Channel::Import),
        For::Request(_, person) => Capture::outside(person),
        For::Link(link, _) => Capture::through(link.id),
        For::Inbox | For::Document(_) | For::Place(_) => Capture::now(Channel::Person),
    };
    let document = match goes {
        For::Document(document) => Some(document),
        For::Inbox | For::Place(_) | For::Import(_) | For::Request(..) | For::Link(..) => None,
    };
    tenancy::within(company, async |tx| {
        if let For::Link(link, browser) = goes {
            link.take(tx, browser).await?;
        }
        db::query!(
            tx,
            "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, part_size, storage_key, s3_upload_id, for_document_id, channel, sent_from)
             VALUES ({company}, {id}, {user}, {form.filename}, {form.mime_type}, {form.size}, {part_size}, {key}, {s3_upload_id}, {document}, {capture.channel}, {capture.sent_from})"
        )
        .insert()
        .await?;
        match goes {
            For::Place(place) => attaching::keep(tx, company, user, id, place).await,
            For::Import(file) => imports::keep(tx, company, file, id).await,
            For::Request(request, person) => {
                requests::keep_from_outside(tx, person, request, id).await
            }
            For::Inbox | For::Document(_) | For::Link(..) => Ok(()),
        }
    })
    .await?;

    let part_count = (form.size + part_size - 1) / part_size;
    Ok(Json(
        json!({ "id": id, "part_size": part_size, "part_count": part_count }),
    ))
}

pub async fn status(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Params(id): Params<Ulid>,
) -> laravel::Result<Json<Value>> {
    let upload = Sender::of(&user, &session).await?.own(id).await?;
    Ok(Json(standing(&storage, &upload).await?))
}

/// How far `upload` is.
pub(super) async fn standing(storage: &Storage, upload: &Upload) -> laravel::Result<Value> {
    let uploaded: Vec<i32> = if upload.status == "uploading" {
        match stored_parts(storage, upload).await? {
            Some(parts) => parts.into_iter().map(|(n, _, _)| n).collect(),
            // Assembled, but we stopped before saying so: `complete` again.
            None if assembled(storage, upload).await? => (1..=upload.part_count()).collect(),
            // Nothing to carry on with, so the browser starts afresh.
            None => laravel::abort!(404),
        }
    } else {
        Vec::new()
    };

    Ok(json!({
        "id": upload.id,
        "status": upload.status,
        "part_size": upload.part_size,
        "part_count": upload.part_count(),
        "uploaded": uploaded,
    }))
}

pub async fn sign_parts(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Params(id): Params<Ulid>,
    Valid(form): Valid<SignParts>,
) -> laravel::Result<Json<Value>> {
    let upload = Sender::of(&user, &session).await?.own(id).await?;
    addresses(&storage, &upload, &form).await
}

/// Where each part of `upload` that was asked for goes.
pub(super) async fn addresses(
    storage: &Storage,
    upload: &Upload,
    form: &SignParts,
) -> laravel::Result<Json<Value>> {
    if upload.status != "uploading" {
        invalid!(parts => "This upload is already finished.");
    }
    if form.parts.is_empty()
        || form.parts.len() > 100
        || form
            .parts
            .iter()
            .any(|n| *n < 1 || *n > upload.part_count())
    {
        invalid!(parts => "Ask for between 1 and 100 parts of this upload.");
    }

    let client = storage.quarantine()?;
    let mut urls = Vec::with_capacity(form.parts.len());
    for &part in &form.parts {
        let signed = client
            .upload_part()
            .bucket(&storage.quarantine_bucket)
            .key(&upload.storage_key)
            .upload_id(&upload.s3_upload_id)
            .part_number(part)
            // Signed too, so the address takes this part and nothing bigger:
            // storage would otherwise accept 5 GB on each (Q6, D-177).
            .content_length(upload.part_bytes(part))
            .presigned(PresigningConfig::expires_in(PART_URL_LIFETIME).map_err(s3_error)?)
            .await
            .map_err(s3_error)?;
        urls.push(json!({ "part": part, "url": signed.uri() }));
    }

    Ok(Json(json!({ "parts": urls })))
}

pub async fn complete(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Params(id): Params<Ulid>,
) -> laravel::Result<Json<Value>> {
    finish(Sender::of(&user, &session).await?, &storage, id).await
}

/// Put the parts of upload `id` together and have the file checked.
pub(super) async fn finish(
    by: Sender,
    storage: &Storage,
    id: Ulid,
) -> laravel::Result<Json<Value>> {
    let (company, upload) = (by.company, by.own(id).await?);
    if upload.status != "uploading" {
        return Ok(Json(json!({ "id": upload.id, "status": upload.status })));
    }

    let whole = match stored_parts(storage, &upload).await? {
        Some(parts) => assemble(storage, &upload, parts).await?,
        // An earlier request got this far and no further, or is right now.
        None => assembled(storage, &upload).await?,
    };
    if !whole {
        // Checked and cleared away already, by an earlier request's check?
        match Upload::find(company, id).await? {
            Some(now) if now.status != "uploading" => {
                return Ok(Json(json!({ "id": now.id, "status": now.status })));
            }
            _ => invalid!(parts => GONE),
        }
    }

    // Two requests can both come here, and the first one's file may be
    // checked before the second: only the first queues the check (D-176).
    let status = tenancy::within(company, async |tx| {
        let first = db::query!(
            tx,
            "UPDATE uploads SET status = 'quarantined', updated_at = now()
             WHERE id = {upload.id} AND status = 'uploading'"
        )
        .update()
        .await?;
        if first == 1 {
            // Queued after the commit, onto the worker's own queue: a file
            // of an import behind what people send themselves (W15.4).
            let scan = ScanUpload {
                company_id: company,
                upload_id: upload.id,
            };
            if imports::brings(tx, upload.id).await? {
                scan.dispatch().on_queue(imports::LATER).await?;
            } else {
                scan.dispatch().await?;
            }
        }
        status_of(tx, upload.id).await
    })
    .await?;
    let Some(status) = status else {
        // Cancelled meanwhile.
        laravel::abort!(404)
    };

    Ok(Json(json!({ "id": upload.id, "status": status })))
}

/// The status of an upload; none when it is gone.
async fn status_of(tx: &mut Transaction<'_>, id: Ulid) -> laravel::Result<Option<String>> {
    db::query!(tx, "SELECT status FROM uploads WHERE id = {id}")
        .scalar()
        .await
}

/// Have storage make the whole file of `parts`, once all of them are there.
/// False when it no longer has them, nor the file.
async fn assemble(
    storage: &Storage,
    upload: &Upload,
    parts: Vec<(i32, String, i64)>,
) -> laravel::Result<bool> {
    let expected: Vec<i32> = (1..=upload.part_count()).collect();
    let numbers: Vec<i32> = parts.iter().map(|(n, _, _)| *n).collect();
    let total: i64 = parts.iter().map(|(_, _, size)| size).sum();
    if numbers != expected || total != upload.size_bytes {
        invalid!(parts => "Some parts of this file haven't arrived yet.");
    }

    let completed = CompletedMultipartUpload::builder()
        .set_parts(Some(
            parts
                .iter()
                .map(|(number, etag, _)| {
                    CompletedPart::builder()
                        .part_number(*number)
                        .e_tag(etag)
                        .build()
                })
                .collect(),
        ))
        .build();

    let done = storage
        .quarantine()?
        .complete_multipart_upload()
        .bucket(&storage.quarantine_bucket)
        .key(&upload.storage_key)
        .upload_id(&upload.s3_upload_id)
        .multipart_upload(completed)
        .send()
        .await;
    match done {
        // Since the parts were listed, another request had it assembled, or
        // cancelled it.
        Err(error) if no_such_upload(&error) => assembled(storage, upload).await,
        done => done.map(|_| true).map_err(s3_error),
    }
}

/// Keep a held file though it could not be checked completely (W3.3, D-048):
/// an admin's decision, after their password.
pub async fn accept(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let company = abilities::require(&session, user.id, Ability::Admin)
        .await?
        .company;
    let decision = Decision::Accept(reentry::require(&session)?);
    let name = tenancy::within(company, async |tx| {
        quarantine::decide(tx, company, user.id, id, decision).await
    })
    .await?;
    inertia::flash("toast", format!("Accepted “{name}”."))?;
    Ok(Redirect::back())
}

/// Refuse a held file.
pub async fn refuse(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let company = abilities::require(&session, user.id, Ability::Admin)
        .await?
        .company;
    let name = tenancy::within(company, async |tx| {
        quarantine::decide(tx, company, user.id, id, Decision::Refuse).await
    })
    .await?;
    inertia::flash("toast", format!("Refused “{name}”."))?;
    Ok(Redirect::back())
}

/// Put away one of theirs that was not accepted (W3.7).
pub async fn put_away(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let company = abilities::require(&session, user.id, Ability::Use)
        .await?
        .company;
    put_aside::put_away(company, user.id, id).await?;
    Ok(Redirect::back())
}

pub async fn abort(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Params(id): Params<Ulid>,
) -> laravel::Result<Json<Value>> {
    stop(Sender::of(&user, &session).await?, &storage, id).await
}

/// Stop upload `id`, unless it is complete.
pub(super) async fn stop(by: Sender, storage: &Storage, id: Ulid) -> laravel::Result<Json<Value>> {
    let (company, upload) = (by.company, by.own(id).await?);
    let status = tenancy::within(company, async |tx| {
        // Only while it is being sent: one that is complete, even since it
        // was read above, is being checked and keeps its record (D-176).
        let cancelled = db::query!(
            tx,
            "DELETE FROM uploads WHERE id = {upload.id} AND status = 'uploading'"
        )
        .delete()
        .await?;
        if cancelled == 0 {
            return status_of(tx, upload.id).await;
        }
        // Before the commit, so that a refusal by storage keeps the record.
        let dropped = storage
            .quarantine()?
            .abort_multipart_upload()
            .bucket(&storage.quarantine_bucket)
            .key(&upload.storage_key)
            .upload_id(&upload.s3_upload_id)
            .send()
            .await;
        match dropped {
            Err(error) if no_such_upload(&error) => Ok(None),
            dropped => dropped.map(|_| None).map_err(s3_error),
        }
    })
    .await?;

    let status = status.unwrap_or_else(|| "aborted".to_owned());
    Ok(Json(json!({ "id": upload.id, "status": status })))
}
