//! Resumable uploads straight from the browser to quarantine storage.
//!
//! 1. `start` opens an S3 multipart upload and records it.
//! 2. `sign_parts` returns short-lived URLs; the browser PUTs each part
//!    directly to storage, so file bytes never pass through this server.
//! 3. `status` lists the parts storage already holds, so an interrupted
//!    upload carries on where it stopped (after a refresh or a lost signal).
//! 4. `complete` assembles the parts from storage's own list (the browser's
//!    claims are not trusted) and queues the scan on the separate worker.

use aws_sdk_s3::presigning::PresigningConfig;
use aws_sdk_s3::types::{CompletedMultipartUpload, CompletedPart};
use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::db;
use laravel::prelude::*;
use laravel::str::{self, Ulid};
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::abilities::{self, Ability};
use crate::jobs::ScanUpload;
use crate::models::User;
use crate::storage::{PART_URL_LIFETIME, Storage, s3_error};
use crate::tenancy;

#[laravel::input]
#[validate(authenticated)]
pub struct StartUpload {
    #[validate(required, max_length(255))]
    filename: String,
    #[validate(required, max_length(127))]
    mime_type: String,
    #[validate(min_value(1))]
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
}

impl Upload {
    pub fn part_count(&self) -> i32 {
        i32::try_from((self.size_bytes + self.part_size - 1) / self.part_size).unwrap_or(i32::MAX)
    }

    /// Load an upload of `company` by id.
    ///
    /// # Errors
    ///
    /// Returns the query's error.
    pub async fn find(company: Ulid, id: Ulid) -> laravel::Result<Option<Upload>> {
        tenancy::within(company, async |tx| {
            db::query!(
                tx,
                "SELECT id, user_id, filename, mime_type, size_bytes, part_size,
                        storage_key, s3_upload_id, status
                 FROM uploads WHERE id = {id}"
            )
            .select_one_as::<Upload>()
            .await
        })
        .await
    }
}

/// The signed-in user's own upload in their current company, or 404.
async fn own_upload(user: &User, session: &Session, id: Ulid) -> laravel::Result<(Ulid, Upload)> {
    let company = abilities::require(session, user.id, Ability::Use)
        .await?
        .company;
    match Upload::find(company, id).await? {
        Some(upload) if upload.user_id == user.id => Ok((company, upload)),
        _ => laravel::abort!(404),
    }
}

/// Every part storage holds for this upload: (part number, etag, size).
async fn stored_parts(
    storage: &Storage,
    upload: &Upload,
) -> laravel::Result<Vec<(i32, String, i64)>> {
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
            .await
            .map_err(s3_error)?;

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
    Ok(parts)
}

pub async fn start(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Valid(form): Valid<StartUpload>,
) -> laravel::Result<Json<Value>> {
    if form.size > storage.max_size() {
        invalid!(size => "This file is too large.");
    }

    let company = abilities::require(&session, user.id, Ability::Use)
        .await?
        .company;
    let part_size = storage.part_size();
    let id = str::ulid();
    let key = format!("{company}/{id}");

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

    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, part_size, storage_key, s3_upload_id)
             VALUES ({company}, {id}, {user.id}, {form.filename}, {form.mime_type}, {form.size}, {part_size}, {key}, {s3_upload_id})"
        )
        .insert()
        .await?;
        Ok(())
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
    let (_, upload) = own_upload(&user, &session, id).await?;
    let uploaded: Vec<i32> = if upload.status == "uploading" {
        stored_parts(&storage, &upload)
            .await?
            .into_iter()
            .map(|(n, _, _)| n)
            .collect()
    } else {
        Vec::new()
    };

    Ok(Json(json!({
        "id": upload.id,
        "status": upload.status,
        "part_size": upload.part_size,
        "part_count": upload.part_count(),
        "uploaded": uploaded,
    })))
}

pub async fn sign_parts(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Params(id): Params<Ulid>,
    Valid(form): Valid<SignParts>,
) -> laravel::Result<Json<Value>> {
    let (_, upload) = own_upload(&user, &session, id).await?;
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
    let (company, upload) = own_upload(&user, &session, id).await?;
    if upload.status != "uploading" {
        return Ok(Json(json!({ "id": upload.id, "status": upload.status })));
    }

    let parts = stored_parts(&storage, &upload).await?;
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

    storage
        .quarantine()?
        .complete_multipart_upload()
        .bucket(&storage.quarantine_bucket)
        .key(&upload.storage_key)
        .upload_id(&upload.s3_upload_id)
        .multipart_upload(completed)
        .send()
        .await
        .map_err(s3_error)?;

    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "UPDATE uploads SET status = 'quarantined', updated_at = now() WHERE id = {upload.id}"
        )
        .update()
        .await?;
        // Queued after the commit, onto the worker's own queue.
        ScanUpload {
            company_id: company,
            upload_id: upload.id,
        }
        .dispatch()
        .await?;
        Ok(())
    })
    .await?;

    Ok(Json(json!({ "id": upload.id, "status": "quarantined" })))
}

pub async fn abort(
    user: Authenticated<User>,
    session: Session,
    storage: Section<Storage>,
    Params(id): Params<Ulid>,
) -> laravel::Result<Json<Value>> {
    let (company, upload) = own_upload(&user, &session, id).await?;
    if upload.status == "uploading" {
        storage
            .quarantine()?
            .abort_multipart_upload()
            .bucket(&storage.quarantine_bucket)
            .key(&upload.storage_key)
            .upload_id(&upload.s3_upload_id)
            .send()
            .await
            .map_err(s3_error)?;
        tenancy::within(company, async |tx| {
            db::query!(tx, "DELETE FROM uploads WHERE id = {upload.id}")
                .delete()
                .await?;
            Ok(())
        })
        .await?;
    }

    Ok(Json(json!({ "id": upload.id, "status": "aborted" })))
}
