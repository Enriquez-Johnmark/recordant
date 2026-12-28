//! Attaching a file on a Contact's or a Project's page (W6.4, D-113, D-120,
//! D-180): the file is filed directly once it is checked, not through the
//! Inbox, with the Document type, Folder and Link its uploader chose.
//!
//! - It takes Contribute on the Folder, asked when the upload starts and
//!   again when the checks are done, as for a new Version (D-158).
//! - What no longer fits by then loses nothing: the file waits in the Inbox
//!   as an ordinary upload does.
//! - Until it is filed only its uploader is told of it, on that page: its
//!   Folder may be closed to an Inbox reviewer.
//! - An admin may give a type the Folder it starts with. The page offers it
//!   only to someone who can file there, so its name never leaks.

use std::collections::BTreeMap;

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::validation::{InvalidInput, invalid};

use crate::access::{self, Level, Seen};
use crate::activity::{self, Event};
use crate::document_types::{self, DocumentType};
use crate::duplicates;
use crate::imports::{self, Typed};
use crate::links::{self, Chosen, To};
use crate::requests;
use crate::sensitivity::{self, Choice, NOT_A_CHOICE};
use crate::templates::Making;
use crate::tenancy;
use crate::versions::{self, Labels};

/// What a Folder is told that is not there, closed to the person, or one
/// they cannot file in: the same for each.
pub const CHOOSE_FOLDER: &str = "Choose a Folder you can file in.";

/// Where a file goes, as its uploader chose.
pub struct Place {
    pub document_type: Option<Ulid>,
    pub folder: Option<Ulid>,
    /// None for a file of an import (W15.4), which is filed without one.
    pub link: Option<Chosen>,
    /// The request it is sent for (W10.3).
    pub request: Option<Ulid>,
}

/// A place that fits, held until the transaction ends.
struct Fit {
    document_type: DocumentType,
    folder: Ulid,
    /// The Link type, and the Contact or Project.
    link: Option<(Ulid, Ulid)>,
}

/// `place` when `user` may file there now, or what is wrong with it.
async fn fit(
    tx: &mut Transaction<'_>,
    user: i64,
    place: &Place,
) -> laravel::Result<Result<Fit, links::Refusal>> {
    if let Some(id) = place.document_type {
        document_types::keep(tx, id).await?;
    }
    let offered = document_types::offered(tx).await?;
    let Some(document_type) = offered
        .into_iter()
        .find(|one| Some(one.id) == place.document_type)
    else {
        return Ok(Err(("document_type", document_types::NOT_OFFERED)));
    };
    let Some(folder) = place.folder else {
        return Ok(Err(("folder", CHOOSE_FOLDER)));
    };
    access::keep_folder(tx, folder).await?;
    if access::level(tx, user, folder)
        .await?
        .is_none_or(|level| level < Level::Contribute)
    {
        return Ok(Err(("folder", CHOOSE_FOLDER)));
    }
    let link = match &place.link {
        Some(link) => match links::fitting(tx, link).await? {
            Ok((link_type, record)) => Some((link_type.id, record)),
            Err(refusal) => return Ok(Err(refusal)),
        },
        None => None,
    };
    Ok(Ok(Fit {
        document_type,
        folder,
        link,
    }))
}

/// Refuse to start sending a file to `place` when `user` may not file there.
///
/// # Errors
///
/// Returns a form error for what does not fit, or the database's error.
pub async fn check(tx: &mut Transaction<'_>, user: i64, place: &Place) -> laravel::Result<()> {
    match fit(tx, user, place).await? {
        Err((field, message)) => {
            let mut errors = InvalidInput::new();
            errors.add(field.to_owned(), message.to_owned());
            Err(errors.into())
        }
        Ok(fit) => match place.request {
            Some(request) => fits_request(tx, request, &fit, place).await,
            None => Ok(()),
        },
    }
}

/// Refuse a file that `request` does not ask for.
async fn fits_request(
    tx: &mut Transaction<'_>,
    request: Ulid,
    fit: &Fit,
    place: &Place,
) -> laravel::Result<()> {
    let fits = match (&place.link, fit.link) {
        (Some(link), Some((_, record))) => {
            requests::fitting(tx, request, (link.to, record), fit.document_type.id).await?
        }
        _ => Err(requests::ENDED),
    };
    if let Err(message) = fits {
        invalid!(document_type => message);
    }
    Ok(())
}

/// Keep `place` with the `upload` just started, in the same transaction.
///
/// # Errors
///
/// As [`check`].
pub async fn keep(
    tx: &mut Transaction<'_>,
    company: Ulid,
    user: i64,
    upload: Ulid,
    place: &Place,
) -> laravel::Result<()> {
    let fit = match fit(tx, user, place).await? {
        Ok(fit) => fit,
        Err((field, message)) => {
            let mut errors = InvalidInput::new();
            errors.add(field.to_owned(), message.to_owned());
            return Err(errors.into());
        }
    };
    if let Some(request) = place.request {
        fits_request(tx, request, &fit, place).await?;
    }
    let (link_type, record) = fit.link.unzip();
    let (contact, project) = match (&place.link, record) {
        (Some(link), Some(record)) => link.to.either(record),
        _ => (None, None),
    };
    db::query!(
        tx,
        "INSERT INTO upload_attachments (company_id, upload_id, document_type_id, folder_id,
                                         link_type_id, contact_id, project_id, request_id)
         VALUES ({company}, {upload}, {fit.document_type.id}, {fit.folder}, {link_type},
                 {contact}, {project}, {place.request})"
    )
    .insert()
    .await?;
    Ok(())
}

#[derive(db::FromRow)]
struct PlaceRow {
    document_type_id: Option<Ulid>,
    folder_id: Option<Ulid>,
    link_type_id: Option<Ulid>,
    contact_id: Option<Ulid>,
    project_id: Option<Ulid>,
    /// What the CSV file of an import says of it (W15.4).
    #[db(json)]
    typed: Option<Typed>,
    file_as: Option<String>,
}

/// File `document`, just made from `upload` and still in the Inbox, where the
/// upload was sent. Gives false, and leaves it in the Inbox, when that no
/// longer fits or the upload was for the Inbox all along.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn file(
    tx: &mut Transaction<'_>,
    company: Ulid,
    (upload, user): (Ulid, i64),
    document: Ulid,
    title: &str,
    made: Option<&Making>,
) -> laravel::Result<bool> {
    let row = db::query!(
        tx,
        "SELECT a.document_type_id, a.folder_id, a.link_type_id, a.contact_id, a.project_id, f.typed, f.file_as
         FROM upload_attachments a
         LEFT JOIN import_files f ON f.company_id = a.company_id AND f.upload_id = a.upload_id
         WHERE a.upload_id = {upload}"
    )
    .select_as::<PlaceRow>()
    .await?
    .pop();
    let Some(row) = row else { return Ok(false) };
    let place = Place {
        document_type: row.document_type_id,
        folder: row.folder_id,
        link: row.link_type_id.map(|link_type| Chosen {
            to: if row.contact_id.is_some() {
                To::Contact
            } else {
                To::Project
            },
            id: row
                .contact_id
                .or(row.project_id)
                .map(|record| record.to_string()),
            link_type: Some(link_type.to_string()),
        }),
        // Filled below if it is still open: the file is filed all the same.
        request: None,
    };
    let Ok(fit) = fit(tx, user, &place).await? else {
        return Ok(false);
    };
    // The person chooses first, in the Inbox (W3.8, D-194).
    if access::knows_same_file(tx, user, document).await? {
        return Ok(false);
    }
    // Its details are filled in on its own page: it starts with nothing but
    // the label its type starts with, unless an import says more of it.
    let (document_type, folder) = (fit.document_type, fit.folder);
    let typed = row.typed.unwrap_or_default();
    let Ok((standard, details)) = typed.fitted(&document_type) else {
        return Ok(false);
    };
    let named = if row.file_as.is_some() {
        imports::title_of(title)
    } else {
        title
    };
    let title = typed.title.as_deref().unwrap_or(named);
    let (amount, currency) = standard
        .amount
        .as_ref()
        .map(|a| (a.amount.as_str(), a.currency.as_str()))
        .unzip();
    db::query!(
        tx,
        "UPDATE documents
         SET status = 'filed', document_type_id = {document_type.id}, folder_id = {folder},
             title = {title}, type_details = {details}::jsonb, reference = {standard.reference},
             document_date = {standard.document_date}, amount = {amount}::text::numeric, currency = {currency},
             expiry_date = {standard.expiry_date}, event_date = {standard.event_date},
             sensitivity = {standard.sensitivity}, filed_by = {user}, filed_at = now(),
             updated_at = now()
         WHERE id = {document} AND status = 'inbox'"
    )
    .update()
    .await?;
    // What we made of a template waits for someone to read it (D-217).
    let file_as = match made {
        Some(_) => "draft",
        None => row
            .file_as
            .as_deref()
            .unwrap_or(document_type.default_file_as.as_str()),
    };
    let event = Event::DocumentFiled {
        document,
        document_type: document_type.id,
        type_name: &document_type.name,
        file_as,
        folder,
        title,
        standard: &standard,
        details: &details,
        labels: &Labels::default(),
    };
    activity::record(tx, company, Some(user), &event).await?;
    if file_as == "official" {
        versions::file_as_official(tx, company, user, document).await?;
    }
    if let Some(link) = place.link {
        links::while_filing(tx, company, user, document, &[link]).await?;
    }
    requests::filled(
        tx,
        company,
        user,
        document,
        (document, Some(document_type.id)),
    )
    .await?;
    // What was typed is in the Document now, and nowhere else.
    db::query!(
        tx,
        "UPDATE import_files SET typed = NULL WHERE upload_id = {upload}"
    )
    .update()
    .await?;
    // The Project may be deleted meanwhile, which loses the Link alone.
    if let Some(second) = made.and_then(Making::second_link)
        && links::fitting(tx, &second).await?.is_ok()
    {
        links::while_filing(tx, company, user, document, &[second]).await?;
    }
    duplicates::tell(tx, company, user, document).await?;
    Ok(true)
}

#[derive(db::FromRow)]
struct DefaultRow {
    type_id: Ulid,
    folder_id: Ulid,
}

async fn chosen(tx: &mut Transaction<'_>) -> laravel::Result<BTreeMap<Ulid, Ulid>> {
    Ok(
        db::query!(tx, "SELECT type_id, folder_id FROM document_type_folders")
            .select_as::<DefaultRow>()
            .await?
            .into_iter()
            .map(|row| (row.type_id, row.folder_id))
            .collect(),
    )
}

/// The Folder each type starts with for someone who can file into `folders`,
/// by type. One whose Folder is not among them is left out.
///
/// # Errors
///
/// Returns the database's error.
pub async fn defaults(
    tx: &mut Transaction<'_>,
    folders: &[Seen],
) -> laravel::Result<BTreeMap<Ulid, Ulid>> {
    let mut defaults = chosen(tx).await?;
    defaults.retain(|_, folder| folders.iter().any(|seen| seen.id == *folder));
    Ok(defaults)
}

/// The Folder each type starts with, for an admin whose `choices` these are:
/// none when it is one whose name they may not know.
///
/// # Errors
///
/// Returns the database's error.
pub async fn defaults_for_admin(
    tx: &mut Transaction<'_>,
    choices: &[Choice],
) -> laravel::Result<BTreeMap<Ulid, Option<Ulid>>> {
    Ok(chosen(tx)
        .await?
        .into_iter()
        .map(|(of, folder)| {
            let known = choices.iter().any(|choice| choice.id == folder);
            (of, known.then_some(folder))
        })
        .collect())
}

/// Have files of `document_type` start with `folder` when attached, or with
/// none. For company admins; the handler checks that. It changes nobody's
/// access, so it needs no password re-entry.
///
/// # Errors
///
/// 404 for a type the company does not have, a form error under `folder` for
/// one that is not among the admin's `sensitivity::choices`, or the
/// database's error.
pub async fn set_default(
    company: Ulid,
    actor: i64,
    document_type: Ulid,
    folder: Option<Ulid>,
) -> laravel::Result<()> {
    tenancy::within(company, async |tx| {
        // One change at a time, so each entry's old Folder is the one before.
        db::query!(
            tx,
            "SELECT id FROM document_types WHERE id = {document_type} FOR UPDATE"
        )
        .select()
        .await?;
        let Some(of) = document_types::named(tx, document_type).await? else {
            laravel::abort!(404)
        };
        if let Some(folder) = folder
            && !sensitivity::choices(tx, actor)
                .await?
                .iter()
                .any(|choice| choice.id == folder)
        {
            invalid!(folder => NOT_A_CHOICE);
        }
        let old = chosen(tx).await?.get(&document_type).copied();
        if old == folder {
            return Ok(());
        }
        if let Some(folder) = folder {
            db::query!(
                tx,
                "INSERT INTO document_type_folders (company_id, type_id, folder_id)
                 VALUES ({company}, {document_type}, {folder})
                 ON CONFLICT (company_id, type_id) DO UPDATE SET folder_id = excluded.folder_id"
            )
            .insert()
            .await?;
        } else {
            db::query!(
                tx,
                "DELETE FROM document_type_folders WHERE type_id = {document_type}"
            )
            .delete()
            .await?;
        }
        let event = Event::DefaultFolderChanged {
            document_type,
            name: &of.name,
            old,
            new: folder,
        };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await
}
