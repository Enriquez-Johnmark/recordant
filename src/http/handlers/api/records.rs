//! Contacts and Projects, with the Documents linked to them.

use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::invalid;
use serde_json::{Value, json};

use super::{Scope, connections, made, one, paged};
use crate::access::{self, Level};
use crate::connections::Connected;
use crate::contacts::{self, Contact};
use crate::http::handlers::contacts::{ContactForm, Showing as Contacts, page_number};
use crate::http::handlers::projects::{ProjectForm, Showing as Projects};
use crate::links::{self, To};
use crate::merges;
use crate::projects::{self, Project};
use crate::tenancy;

const REVISION_NEEDED: &str =
    "Send the revision you read, so that nobody's change in between is lost.";

pub async fn contacts(Query(showing): Query<Contacts>) -> laravel::Result<Json<Value>> {
    let by = connections::require(Scope::Read).await?;
    let page = showing.page();
    let (found, total) = tenancy::within(by.company, async |tx| {
        let changes = contacts::may_change(tx, by.user, by.abilities).await?;
        contacts::list(tx, &showing.asked(), changes, page).await
    })
    .await?;
    let found = found.into_iter().map(|one| {
        json!({
            "id": one.id,
            "name": one.name,
            "kind": one.kind,
            "client": one.client,
            "supplier": one.supplier,
            "tin": one.tin,
            "email": one.email,
            "phone": one.phone,
        })
    });
    Ok(paged(found.collect(), page, contacts::PER_PAGE, total))
}

/// A Contact. A duplicate that was merged into another answers as that one,
/// whose id is in the answer (D-225).
async fn contact_now(by: &Connected, id: Ulid) -> laravel::Result<Value> {
    let Contact {
        id, revision, card, ..
    } = tenancy::within(by.company, async |tx| {
        let id = merges::standing(tx, (To::Contact, id)).await?;
        let changes = contacts::may_change(tx, by.user, by.abilities).await?;
        contacts::find(tx, id, changes).await
    })
    .await?;
    Ok(json!({
        "id": id,
        "revision": revision,
        "name": card.name,
        "kind": card.kind,
        "client": card.client,
        "supplier": card.supplier,
        "tin": card.tin,
        "address": card.address,
        "email": card.email,
        "phone": card.phone,
        "people": card.people,
    }))
}

pub async fn contact(Params(id): Params<Ulid>) -> laravel::Result<Json<Value>> {
    let by = connections::require(Scope::Read).await?;
    Ok(one(contact_now(&by, id).await?))
}

pub async fn add_contact(
    Valid(form): Valid<ContactForm>,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    let by = connections::require(Scope::Write).await?;
    let who = (by.user, by.abilities);
    let id = contacts::add(by.company, who, &form.sent(), form.anyway).await?;
    Ok(made(contact_now(&by, id).await?))
}

/// Change a Contact to what is sent: a part left out is cleared.
pub async fn change_contact(
    Params(id): Params<Ulid>,
    Valid(form): Valid<ContactForm>,
) -> laravel::Result<Json<Value>> {
    let by = connections::require(Scope::Write).await?;
    let Some(revision) = form.revision else {
        invalid!(revision => REVISION_NEEDED)
    };
    let who = (by.user, by.abilities);
    contacts::change(by.company, who, id, revision, &form.sent(), form.anyway).await?;
    Ok(one(contact_now(&by, id).await?))
}

pub async fn projects(Query(showing): Query<Projects>) -> laravel::Result<Json<Value>> {
    let by = connections::require(Scope::Read).await?;
    let page = showing.page();
    let (found, total) = tenancy::within(by.company, async |tx| {
        projects::list(tx, &showing.asked(), page, projects::PER_PAGE).await
    })
    .await?;
    let found = found.into_iter().map(|one| {
        json!({
            "id": one.id,
            "name": one.name,
            "code": one.code,
            "status": one.status,
            "starts_on": one.starts_on,
            "ends_on": one.ends_on,
            "contact_id": one.contact_id,
            "contact": one.contact,
        })
    });
    Ok(paged(found.collect(), page, projects::PER_PAGE, total))
}

/// As [`contact_now`], for a Project.
async fn project_now(by: &Connected, id: Ulid) -> laravel::Result<Value> {
    let Project {
        id, revision, card, ..
    } = tenancy::within(by.company, async |tx| {
        let id = merges::standing(tx, (To::Project, id)).await?;
        projects::find(tx, id).await
    })
    .await?;
    Ok(json!({
        "id": id,
        "revision": revision,
        "name": card.name,
        "code": card.code,
        "status": card.status,
        "starts_on": card.starts_on,
        "ends_on": card.ends_on,
        "contact_id": card.contact_id,
        "contact": card.contact,
    }))
}

pub async fn project(Params(id): Params<Ulid>) -> laravel::Result<Json<Value>> {
    let by = connections::require(Scope::Read).await?;
    Ok(one(project_now(&by, id).await?))
}

pub async fn add_project(
    Valid(form): Valid<ProjectForm>,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    let by = connections::require(Scope::Write).await?;
    let who = (by.user, by.abilities);
    let id = projects::add(by.company, who, &form.sent(), form.anyway).await?;
    Ok(made(project_now(&by, id).await?))
}

/// Change a Project to what is sent: a part left out is cleared.
pub async fn change_project(
    Params(id): Params<Ulid>,
    Valid(form): Valid<ProjectForm>,
) -> laravel::Result<Json<Value>> {
    let by = connections::require(Scope::Write).await?;
    let Some(revision) = form.revision else {
        invalid!(revision => REVISION_NEEDED)
    };
    let who = (by.user, by.abilities);
    projects::change(by.company, who, id, revision, &form.sent(), form.anyway).await?;
    Ok(one(project_now(&by, id).await?))
}

/// The page of a record's Documents, and the type they are narrowed to.
#[laravel::query]
pub struct Which {
    page: Option<String>,
    #[serde(rename = "type")]
    document_type: Option<Ulid>,
}

pub async fn contact_documents(
    Params(id): Params<Ulid>,
    Query(which): Query<Which>,
) -> laravel::Result<Json<Value>> {
    documents((To::Contact, id), &which).await
}

pub async fn project_documents(
    Params(id): Params<Ulid>,
    Query(which): Query<Which>,
) -> laravel::Result<Json<Value>> {
    documents((To::Project, id), &which).await
}

/// The Documents linked to a Contact or a Project that the connection's
/// person can open, and no word of any other.
async fn documents((to, id): (To, Ulid), which: &Which) -> laravel::Result<Json<Value>> {
    let by = connections::require(Scope::Read).await?;
    let found = access::within(by.company, by.user, async |tx, gate| {
        let id = merges::standing(tx, (to, id)).await?;
        match to {
            To::Contact => drop(contacts::find(tx, id, false).await?),
            To::Project => drop(projects::find(tx, id).await?),
        }
        let seen = access::folders(tx, by.user, Level::View).await?;
        let page = page_number(which.page.as_deref());
        links::documents(tx, gate, (to, id), (&seen, &[]), which.document_type, page).await
    })
    .await?;
    let documents = found.documents.into_iter().map(|one| {
        json!({
            "id": one.id,
            "title": one.title,
            "type": one.type_name,
            "link_types": one.link_types,
            "folder": one.folder,
            "reference": one.reference,
            "document_date": one.document_date,
            "expired": one.expired,
            "official": one.official,
        })
    });
    Ok(paged(
        documents.collect(),
        found.page,
        found.per_page,
        found.total,
    ))
}
