//! The Inbox: captured files waiting to be filed, with the filing panel
//! beside the list (D-112). After filing, the next item is selected.
//!
//! An item is visible to the person who captured it and to Inbox reviewers
//! (D-092, W1.8), who can also file it. To anyone else in the company it
//! does not exist (404), as for another company's items.
//!
//! Filing puts it in a Folder the person holds Contribute on (W2.7, D-151);
//! the panel offers only those, and any other Folder is refused as an
//! invalid choice, whether it exists or not.

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use std::collections::BTreeMap;

use laravel::str::{self, Ulid};
use laravel::validation::{InvalidInput, invalid};
use serde::Serialize;

use crate::abilities::{self, Ability};
use crate::access::{self, Level};
use crate::activity::{self, Event};
use crate::models::User;
use crate::{details, document_types, tenancy, versions};

/// What a Folder the person cannot file into is told: the same whether it
/// exists or not.
const FOLDER_REFUSED: &str = "Choose a Folder you can file into.";

enum Filing {
    Filed,
    /// No such Inbox item for this person.
    NotFound,
    FolderRefused,
    /// Not one of the company's types offered for filing.
    TypeRefused,
    /// A value of the type's fields does not fit.
    DetailsRefused(InvalidInput),
}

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
    #[validate(required, max_length(26))]
    document_type: String,
    #[validate(required, one_of("official", "draft"))]
    file_as: String,
    #[validate(required, max_length(255))]
    title: String,
    #[serde(default)]
    #[validate(max_length(255))]
    reference: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    document_date: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    amount: Option<String>,
    #[serde(default)]
    #[validate(max_length(3))]
    currency: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    expiry_date: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    event_date: Option<String>,
    #[validate(required, max_length(26))]
    folder: String,
    #[serde(default)]
    #[validate(max_length(255))]
    paper_location: Option<String>,
    /// The values of the type's fields, by field id, as typed (D-153).
    #[serde(default)]
    #[validate(each(max_length(1000)))]
    details: BTreeMap<String, Option<String>>,
    /// An amount field's currency, by field id.
    #[serde(default)]
    #[validate(each(max_length(3)))]
    currencies: BTreeMap<String, Option<String>>,
}

/// The Inbox items `user_id` may see: their own, or everyone's for a reviewer.
async fn items(company: Ulid, user_id: i64, reviewer: bool) -> laravel::Result<Vec<InboxItem>> {
    tenancy::within(company, async |tx| {
        db::query!(
            tx,
            "SELECT u.id, u.document_id, u.filename, u.status, u.size_bytes,
                    coalesce(o.media_type, u.mime_type) AS mime_type,
                    to_char(u.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
                    u.reject_reason, usr.name AS uploader, u.sha256
             FROM uploads u
             JOIN users usr ON usr.id = u.user_id
             LEFT JOIN documents d ON d.company_id = u.company_id AND d.id = u.document_id
             LEFT JOIN versions v ON v.company_id = d.company_id AND v.document_id = d.id AND v.number = 1
             LEFT JOIN original_files o ON o.company_id = v.company_id AND o.version_id = v.id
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

    // Where the person may file (W2.7).
    let folders = tenancy::within(company, async |tx| {
        access::folders(tx, user.id, Level::Contribute).await
    })
    .await?;
    let folders: Vec<_> = folders
        .into_iter()
        .map(|folder| serde_json::json!({ "id": folder.id, "path": folder.path }))
        .collect();

    // The types offered for filing, with their fields (W2.3).
    let types = tenancy::within(company, async |tx| document_types::offered(tx).await).await?;

    Ok(inertia::render(
        "Inbox",
        props! {
            company => company_name,
            items => items,
            waiting => waiting,
            selected => selected,
            document_types => types,
            folders => folders,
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
    // The standard details, asked for on every type (W2.5, D-156).
    let mut errors = InvalidInput::new();
    let standard = details::Standard::default().with(
        details::Sent {
            reference: Some(form.reference.as_deref()),
            document_date: Some(form.document_date.as_deref()),
            amount: Some(form.amount.as_deref()),
            currency: form.currency.as_deref(),
            expiry_date: Some(form.expiry_date.as_deref()),
            event_date: Some(form.event_date.as_deref()),
        },
        &mut errors,
    );
    if !errors.is_empty() {
        return Err(errors.into());
    }
    let (amount, currency) = standard
        .amount
        .as_ref()
        .map(|a| (a.amount.as_str(), a.currency.as_str()))
        .unzip();

    let Ok(folder) = form.folder.parse::<Ulid>() else {
        invalid!(folder => FOLDER_REFUSED);
    };

    let filed = tenancy::within(company, async |tx| {
        // Another company's type, a retired one or none is not on the list.
        let offered = document_types::offered(tx).await?;
        let Some(document_type) = form
            .document_type
            .parse::<Ulid>()
            .ok()
            .and_then(|id| document_types::find(&offered, id))
        else {
            return Ok(Filing::TypeRefused);
        };
        let details = match document_types::values(document_type, &form.details, &form.currencies) {
            Ok(details) => details,
            Err(errors) => return Ok(Filing::DetailsRefused(errors)),
        };
        let level = access::level(tx, user.id, folder).await?;
        if level.is_none_or(|level| level < Level::Contribute) {
            return Ok(Filing::FolderRefused);
        }
        let filed = db::query!(
            tx,
            "UPDATE documents
             SET status = 'filed', document_type_id = {document_type.id},
                 type_details = {details}::jsonb, title = {form.title},
                 reference = {standard.reference}, document_date = {standard.document_date},
                 amount = {amount}::text::numeric, currency = {currency},
                 expiry_date = {standard.expiry_date}, event_date = {standard.event_date},
                 folder_id = {folder}, paper_location = nullif({form.paper_location}::text, ''),
                 filed_by = {user.id}, filed_at = now(), updated_at = now()
             WHERE id = {document} AND status = 'inbox' AND (created_by = {user.id} OR {reviewer})"
        )
        .update()
        .await?;
        if filed == 1 {
            activity::record(
                tx,
                company,
                Some(user.id),
                &Event::DocumentFiled {
                    document,
                    document_type: document_type.id,
                    type_name: &document_type.name,
                    file_as: &form.file_as,
                    folder,
                    title: &form.title,
                    standard: &standard,
                    details: &details,
                },
            )
            .await?;
            // Filed as Official, Version 1 is the Official one (D-036,
            // D-150); filed as a Draft it stays one.
            if form.file_as == "official" {
                versions::file_as_official(tx, company, user.id, document).await?;
            }
        }
        Ok(if filed == 1 {
            Filing::Filed
        } else {
            Filing::NotFound
        })
    })
    .await?;

    match filed {
        Filing::Filed => {}
        Filing::NotFound => laravel::abort!(404),
        Filing::FolderRefused => invalid!(folder => FOLDER_REFUSED),
        Filing::TypeRefused => invalid!(document_type => document_types::NOT_OFFERED),
        Filing::DetailsRefused(errors) => return Err(errors.into()),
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
