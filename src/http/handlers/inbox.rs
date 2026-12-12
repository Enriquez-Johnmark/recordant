//! The Inbox: captured files waiting to be filed, with the filing panel
//! beside the list (D-112). After filing, the next item is selected.
//!
//! An item is visible to the person who captured it and to Inbox reviewers
//! (D-092, W1.8), who can also file it. To anyone else in the company it
//! does not exist (404), as for another company's items.

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::str::{self, Ulid};
use laravel::validation::invalid;
use serde::Serialize;

use crate::abilities::{self, Ability};
use crate::models::User;
use crate::tenancy;

/// Document types offered while filing, with the default "file as" choice.
pub const DOCUMENT_TYPES: &[(&str, &str)] = &[
    ("Invoice (purchase)", "official"),
    ("Official receipt", "official"),
    ("Bank statement", "official"),
    ("Contract", "official"),
    ("Permit or licence", "official"),
    ("Court filing", "official"),
    ("Letter", "draft"),
    ("Other", "draft"),
];

#[derive(Serialize, db::FromRow)]
pub struct InboxItem {
    id: Ulid,
    document_id: Option<Ulid>,
    filename: String,
    status: String,
    size_bytes: i64,
    mime_type: String,
    created_at: String,
    reject_reason: Option<String>,
    uploader: String,
    sha256: Option<String>,
}

#[laravel::query]
pub struct Selection {
    item: Option<Ulid>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct FileDocument {
    #[validate(required, max_length(100))]
    doc_type: String,
    #[validate(required, one_of("official", "draft"))]
    file_as: String,
    #[validate(required, max_length(255))]
    title: String,
    #[serde(default)]
    #[validate(max_length(255))]
    reference: Option<String>,
    #[serde(default)]
    document_date: Option<String>,
    #[validate(required, max_length(255))]
    folder: String,
    #[serde(default)]
    #[validate(max_length(255))]
    paper_location: Option<String>,
}

/// The Inbox items `user_id` may see: their own, or everyone's for a reviewer.
async fn items(company: Ulid, user_id: i64, reviewer: bool) -> laravel::Result<Vec<InboxItem>> {
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "SELECT u.id, u.document_id, u.filename, u.status, u.size_bytes,
                    coalesce(v.mime_type, u.mime_type) AS mime_type,
                    to_char(u.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                    u.reject_reason, usr.name AS uploader, u.sha256
             FROM uploads u
             JOIN users usr ON usr.id = u.user_id
             LEFT JOIN documents d ON d.company_id = u.company_id AND d.id = u.document_id
             LEFT JOIN document_versions v ON v.company_id = d.company_id AND v.document_id = d.id AND v.version = 1
             WHERE (u.user_id = {user_id} OR {reviewer}) AND (u.document_id IS NULL OR d.status = 'inbox')
             ORDER BY u.created_at, u.id"
        )
        .select_as::<InboxItem>()
        .await
    })
    .await
}

#[laravel::auth::page(home)]
pub async fn show(
    user: Authenticated<User>,
    session: Session,
    Query(selection): Query<Selection>,
) -> laravel::Result<Response> {
    // Home for our staff is the console; they belong to no company (W1.1).
    if user.is_staff {
        return Ok(Redirect::to("/console").into_response());
    }
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let company = access.company;
    let reviewer = access.abilities.has(Ability::InboxReview);
    let company_name: String = tenancy::within(company, async |tx| {
        db::query!(tx, "SELECT name FROM companies WHERE id = {company}")
            .scalar()
            .await
    })
    .await?
    .unwrap_or_default();

    let items = items(company, user.id, reviewer).await?;
    let waiting = items
        .iter()
        .filter(|item| item.status != "rejected")
        .count();
    let selected = selection
        .item
        .filter(|id| items.iter().any(|item| item.id == *id))
        .or_else(|| {
            items
                .iter()
                .find(|item| item.status == "clean")
                .map(|item| item.id)
        });

    let types: Vec<_> = DOCUMENT_TYPES
        .iter()
        .map(|(name, file_as)| serde_json::json!({ "name": name, "file_as": file_as }))
        .collect();

    Ok(inertia::render(
        "Inbox",
        props! {
            company => company_name,
            items => items,
            waiting => waiting,
            selected => selected,
            document_types => types,
        },
    )
    .into_response())
}

pub async fn file(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Valid(form): Valid<FileDocument>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let company = access.company;
    let reviewer = access.abilities.has(Ability::InboxReview);
    if !DOCUMENT_TYPES
        .iter()
        .any(|(name, _)| *name == form.doc_type)
    {
        invalid!(doc_type => "Choose a document type from the list.");
    }
    let date = form.document_date.as_deref().filter(|d| !d.is_empty());
    if let Some(date) = date
        && date.parse::<laravel::time::civil::Date>().is_err()
    {
        invalid!(document_date => "Enter the date as YYYY-MM-DD.");
    }

    let filed = tenancy::within(company, async |tx| {
        let filed = db::query!(
            tx,
            "UPDATE documents
             SET status = 'filed', doc_type = {form.doc_type}, file_as = {form.file_as}, title = {form.title},
                 reference = nullif({form.reference}::text, ''), document_date = {date}::date,
                 filed_to = {form.folder}, paper_location = nullif({form.paper_location}::text, ''),
                 filed_by = {user.id}, filed_at = now(), updated_at = now()
             WHERE id = {document} AND status = 'inbox' AND (created_by = {user.id} OR {reviewer})"
        )
        .update()
        .await?;
        if filed == 1 {
            let detail = serde_json::json!({ "doc_type": form.doc_type, "file_as": form.file_as, "folder": form.folder }).to_string();
            let entry = str::ulid();
            db::query!(
                tx,
                "INSERT INTO activity_log (company_id, id, actor_id, action, subject_type, subject_id, detail)
                 VALUES ({company}, {entry}, {user.id}, 'document.filed', 'document', {document}, {detail}::jsonb)"
            )
            .insert()
            .await?;
        }
        Ok(filed)
    })
    .await?;

    if filed == 0 {
        laravel::abort!(404);
    }

    inertia::flash("toast", format!("Filed “{}”.", form.title))?;

    // D-112: carry on with the next ready item.
    let next = items(company, user.id, reviewer)
        .await?
        .into_iter()
        .find(|item| item.status == "clean");
    Ok(match next {
        Some(item) => Redirect::to(format!("/inbox?item={}", item.id)),
        None => Redirect::to("/inbox"),
    })
}
