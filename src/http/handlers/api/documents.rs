//! Folders, Documents, their files and their Links.

use laravel::config::Section;
use laravel::http::Download;
use laravel::prelude::*;
use laravel::str::Ulid;
use serde_json::{Value, json};

use super::{Scope, connections, many, one, paged};
use crate::access::{self, Level};
use crate::activity::Origin;
use crate::details::{self, Details};
use crate::document_list::{self, Asked};
use crate::document_types;
use crate::http::handlers::versions::saved;
use crate::links::{self, Chosen, Linked};
use crate::storage::Storage;
use crate::versions::{self, OriginalFile};
use crate::{serving, tenancy};

pub async fn folders() -> laravel::Result<Json<Value>> {
    let by = connections::require(Scope::Read).await?;
    let folders = tenancy::within(by.company, async |tx| {
        access::folders(tx, by.user, Level::View).await
    })
    .await?;
    let folders = folders.into_iter().map(|one| {
        json!({
            "id": one.id,
            "parent_id": one.parent_id,
            "name": one.name,
            "path": one.path,
            "level": one.level,
        })
    });
    Ok(many(folders.collect()))
}

pub async fn document_types() -> laravel::Result<Json<Value>> {
    let by = connections::require(Scope::Read).await?;
    let types = tenancy::within(by.company, async |tx| document_types::all(tx).await).await?;
    let types = types.into_iter().map(|one| {
        let fields = one.fields.iter().map(|field| {
            json!({
                "id": field.id,
                "label": field.label,
                "kind": field.kind,
                "options": field.options,
                "retired": field.retired,
            })
        });
        json!({
            "id": one.id,
            "name": one.name,
            "aliases": one.aliases,
            "retired": one.retired,
            "fields": fields.collect::<Vec<_>>(),
        })
    });
    Ok(many(types.collect()))
}

pub async fn link_types() -> laravel::Result<Json<Value>> {
    let by = connections::require(Scope::Read).await?;
    let types = tenancy::within(by.company, async |tx| links::types(tx).await).await?;
    let types = types.into_iter().map(|one| {
        json!({
            "id": one.id,
            "name": one.name,
            "for_contacts": one.for_contacts,
            "for_projects": one.for_projects,
            "retired": one.retired,
        })
    });
    Ok(many(types.collect()))
}

/// The Documents in one Folder, with the filters of the Folders page.
pub async fn folder_documents(
    Params(folder): Params<Ulid>,
    Query(asked): Query<Asked>,
) -> laravel::Result<Json<Value>> {
    let by = connections::require(Scope::Read).await?;
    let page = access::within(by.company, by.user, async |tx, gate| {
        gate.folder(tx, folder, Level::View).await?;
        let asked = asked.fitted(tx).await?;
        document_list::page(tx, gate, folder, &asked.filter(), asked.order(), asked.page).await
    })
    .await?;
    let documents = page.documents.into_iter().map(|one| {
        json!({
            "id": one.id,
            "title": one.title,
            "type_id": one.type_id,
            "type": one.type_name,
            "reference": one.reference,
            "document_date": one.document_date,
            "amount": one.amount,
            "currency": one.currency,
            "expiry_date": one.expiry_date,
            "expired": one.expired,
            "official": one.official,
        })
    });
    Ok(paged(
        documents.collect(),
        page.page,
        document_list::PER_PAGE,
        page.total,
    ))
}

fn link_of(link: &Linked) -> Value {
    json!({
        "id": link.id,
        "link_type": link.link_type,
        "to": link.to,
        "record_id": link.record_id,
        "name": link.name,
        "code": link.code,
        "deleted": link.deleted_at.is_some(),
    })
}

fn version_of(number: i32, state: &str, added_at: &str, file: &OriginalFile) -> Value {
    json!({
        "number": number,
        "state": state,
        "added_at": added_at,
        "file": {
            "name": file.name,
            "size": file.size,
            "media_type": file.media_type,
            // It was let in without a complete check for viruses, and why.
            "unchecked": file.unchecked,
        },
    })
}

/// A Document with its Links and the Versions its person may know of: with
/// View the Official one alone, and nothing that says there are others
/// (D-158).
pub async fn show(Params(document): Params<Ulid>) -> laravel::Result<Json<Value>> {
    let by = connections::require(Scope::Read).await?;
    let (details, folder, versions, links) =
        access::within(by.company, by.user, async |tx, gate| {
            let folder = gate.document(tx, document, Level::View).await?;
            let level = gate.folder(tx, folder, Level::View).await?;
            let details = details::read(tx, document, level).await?;
            let versions = if level >= Level::Contribute {
                versions::all_of(tx, document, details.type_id, by.user, level)
                    .await?
                    .iter()
                    .map(|one| version_of(one.number, &one.state, &one.added_at, &one.file))
                    .collect()
            } else {
                versions::official_of(tx, document)
                    .await?
                    .iter()
                    .map(|one| version_of(one.number, "official", &one.added_at, &one.file))
                    .collect::<Vec<_>>()
            };
            let links = links::of(tx, document).await?;
            Ok((details, folder, versions, links))
        })
        .await?;
    Ok(one(described(&details, folder, &versions, &links)))
}

fn described(details: &Details, folder: Ulid, versions: &[Value], links: &[Linked]) -> Value {
    let standard = &details.standard;
    let fields = details.fields.iter().map(|one| {
        json!({
            "id": one.field.id,
            "label": one.field.label,
            "kind": one.field.kind,
            "value": one.value,
        })
    });
    json!({
        "id": details.document,
        "title": details.title,
        "type_id": details.type_id,
        "type": details.type_name,
        "folder_id": folder,
        "reference": standard.reference,
        "document_date": standard.document_date,
        "amount": standard.amount.as_ref().map(|one| &one.amount),
        "currency": standard.amount.as_ref().map(|one| &one.currency),
        "expiry_date": standard.expiry_date,
        "event_date": standard.event_date,
        "review_date": standard.review_date,
        "expired": details.expired,
        "sensitivity": standard.sensitivity,
        "fields": fields.collect::<Vec<_>>(),
        "versions": versions,
        "links": links.iter().map(link_of).collect::<Vec<_>>(),
    })
}

/// The Original file of a Version, as the Document page gives it: with its
/// entry in the Activity log, or not at all.
pub async fn file(
    storage: Section<Storage>,
    Params((document, number)): Params<(Ulid, i32)>,
    request: Request,
) -> laravel::Result<Download> {
    let by = connections::require(Scope::Download).await?;
    let origin = Origin::of(&request);
    let version = (document, number);
    let file = serving::original(&storage, by.company, by.user, version, &origin).await?;
    Ok(saved(file))
}

/// Link a Document to a Contact or a Project; answers with all its Links.
pub async fn link(
    Params(document): Params<Ulid>,
    Valid(chosen): Valid<Chosen>,
) -> laravel::Result<Json<Value>> {
    let by = connections::require(Scope::Write).await?;
    links::add(by.company, by.user, document, &chosen).await?;
    links_now(by.company, document).await
}

pub async fn unlink(
    Params((document, link)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Json<Value>> {
    let by = connections::require(Scope::Write).await?;
    links::remove(by.company, by.user, document, link).await?;
    links_now(by.company, document).await
}

/// The Links of a Document whose check was just made.
async fn links_now(company: Ulid, document: Ulid) -> laravel::Result<Json<Value>> {
    let links = tenancy::within(company, async |tx| links::of(tx, document).await).await?;
    Ok(many(links.iter().map(link_of).collect()))
}
