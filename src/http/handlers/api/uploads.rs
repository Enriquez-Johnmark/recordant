//! Sending a file (W3.2): begun here, its parts sent straight to storage,
//! then checked like every other before anyone sees it.

use laravel::config::Section;
use laravel::prelude::*;
use laravel::str::Ulid;
use serde_json::{Value, json};

use super::{Scope, connections, one};
use crate::access;
use crate::http::handlers::uploads::{self, Attached, Sender, SignParts, StartUpload};
use crate::links::To;
use crate::storage::Storage;

async fn sender() -> laravel::Result<Sender> {
    let by = connections::require(Scope::Send).await?;
    Ok(Sender {
        company: by.company,
        user: by.user,
    })
}

fn begun(Json(upload): Json<Value>) -> (StatusCode, Json<Value>) {
    (StatusCode::CREATED, one(upload))
}

/// A file for the Inbox.
pub async fn start(
    storage: Section<Storage>,
    Valid(form): Valid<StartUpload>,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    Ok(begun(
        uploads::begin(sender().await?, &storage, &form).await?,
    ))
}

/// A new Version of a Document.
pub async fn new_version(
    storage: Section<Storage>,
    Params(document): Params<Ulid>,
    Valid(form): Valid<StartUpload>,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    let by = sender().await?;
    Ok(begun(
        uploads::begin_version(by, &storage, document, &form).await?,
    ))
}

/// A Document for a Contact, filed where the request says.
pub async fn for_contact(
    storage: Section<Storage>,
    Params(contact): Params<Ulid>,
    Valid(form): Valid<Attached>,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    let by = sender().await?;
    Ok(begun(
        uploads::attach(by, &storage, (To::Contact, contact), form).await?,
    ))
}

/// The same for a Project.
pub async fn for_project(
    storage: Section<Storage>,
    Params(project): Params<Ulid>,
    Valid(form): Valid<Attached>,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    let by = sender().await?;
    Ok(begun(
        uploads::attach(by, &storage, (To::Project, project), form).await?,
    ))
}

/// How far an upload is, and the Document it became once it is filed.
pub async fn upload(
    storage: Section<Storage>,
    Params(id): Params<Ulid>,
) -> laravel::Result<Json<Value>> {
    let by = sender().await?;
    let upload = by.own(id).await?;
    let mut now = uploads::standing(&storage, &upload).await?;
    let (document, reason) = access::within(by.company, by.user, async |tx, gate| {
        let (document, reason) = uploads::became(tx, id).await?;
        // In the Inbox still, or since where they cannot open it, it is not
        // told of.
        let opens = match document {
            Some(document) => gate.document_level(tx, document).await?.is_some(),
            None => false,
        };
        Ok((document.filter(|_| opens), reason))
    })
    .await?;
    now["document_id"] = json!(document);
    now["reason"] = json!(reason);
    Ok(one(now))
}

pub async fn sign_parts(
    storage: Section<Storage>,
    Params(id): Params<Ulid>,
    Valid(form): Valid<SignParts>,
) -> laravel::Result<Json<Value>> {
    let upload = sender().await?.own(id).await?;
    let Json(addresses) = uploads::addresses(&storage, &upload, &form).await?;
    Ok(one(addresses["parts"].clone()))
}

pub async fn complete(
    storage: Section<Storage>,
    Params(id): Params<Ulid>,
) -> laravel::Result<Json<Value>> {
    let Json(now) = uploads::finish(sender().await?, &storage, id).await?;
    Ok(one(now))
}

pub async fn abort(
    storage: Section<Storage>,
    Params(id): Params<Ulid>,
) -> laravel::Result<Json<Value>> {
    let Json(now) = uploads::stop(sender().await?, &storage, id).await?;
    Ok(one(now))
}
