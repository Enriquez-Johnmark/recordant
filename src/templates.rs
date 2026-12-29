//! Making a Document from a template (W14.10, D-217). A template is an
//! ordinary Word Document with places in it, such as `{{contact.name}}`:
//! there is no mark to set. Its Folder says who may use it, and only its
//! Official Version is used, so a company approves its templates as it
//! approves everything else.
//!
//! - Someone who may download and can file somewhere chooses the Contact and
//!   the Project that the template asks for. What the places will say is
//!   worked out here, on the web server: the scan worker may not read a
//!   Contact (D-189), so it is given these few values and no more. They are
//!   removed as soon as the file is made or refused, by the database.
//! - The file is made on the worker, as part of the check of an upload
//!   (`src/jobs/scan_upload.rs`): it goes through the same checks, and is
//!   filed by the same code as a file attached on a Contact's page
//!   (`src/attaching.rs`), always as a Draft.
//! - A place we don't know stays in the file as it is written, and the page
//!   says so before.

mod word;

use std::collections::BTreeMap;
use std::path::Path;

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::time::Timestamp;
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::access::{self, Gate, Seen};
use crate::attaching::{self, Place};
use crate::captures::{Capture, Channel};
use crate::contacts;
use crate::details;
use crate::document_types::NOT_OFFERED;
use crate::jobs::ScanUpload;
use crate::links::{self, Chosen, To};
use crate::projects::{self, Word};
use crate::reading;
use crate::storage::{Folder, Storage};
use crate::tin;

pub use word::{LARGEST, fill, places};

/// What a place says when the Contact or Project has nothing for it: a line
/// to write on.
pub const EMPTY: &str = "__________";
/// A Word file, the only kind that is filled.
const WORD: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

const OF_CONTACT: [&str; 5] = [
    "contact.name",
    "contact.address",
    "contact.tin",
    "contact.email",
    "contact.phone",
];
const OF_PROJECT: [&str; 2] = ["project.name", "project.code"];
const OF_NEITHER: [&str; 2] = ["company.name", "today"];

pub const NAME_IT: &str = "Give the new Document a name.";
const GONE: &str = "The template is no longer there, or you can no longer open it.";

/// A template someone can use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Template {
    pub id: Ulid,
    pub title: String,
    pub folder: String,
    /// Its Official Version.
    pub number: i32,
    /// The places in it that we fill, as they are written, once each.
    pub places: Vec<String>,
    /// Those we don't know.
    pub unknown: Vec<String>,
    pub asks_contact: bool,
    pub asks_project: bool,
}

/// What a Project's places begin with in this company: a company that says
/// "Matter" may write `{{matter.name}}` as well as `{{project.name}}`. A word
/// that begins other places already is left to those.
fn called(word: &Word) -> String {
    let called: String = word.one.to_lowercase().split_whitespace().collect();
    let taken = OF_CONTACT.iter().chain(&OF_NEITHER).any(|place| {
        place
            .split_once('.')
            .is_some_and(|(first, _)| first == called)
    });
    if taken { "project".to_owned() } else { called }
}

/// Which of our places `place` is.
fn known(place: &str, word: &Word) -> Option<&'static str> {
    let ours = place
        .strip_prefix(&format!("{}.", called(word)))
        .map_or_else(|| place.to_owned(), |rest| format!("project.{rest}"));
    OF_CONTACT
        .iter()
        .chain(&OF_PROJECT)
        .chain(&OF_NEITHER)
        .copied()
        .find(|one| *one == ours)
}

/// Every place there is, as the guide shows them, in the company's words.
#[must_use]
pub fn every_place(word: &Word) -> Vec<String> {
    let called = called(word);
    OF_CONTACT
        .iter()
        .chain(&OF_PROJECT)
        .chain(&OF_NEITHER)
        .map(|place| place.replace("project.", &format!("{called}.")))
        .collect()
}

/// The templates the person of `gate` can use, by title, or `document` alone
/// if it is one. `seen` are the Folders they can open.
///
/// # Errors
///
/// Returns the database's error.
pub async fn list(
    tx: &mut Transaction<'_>,
    gate: &Gate,
    seen: &[Seen],
    document: Option<Ulid>,
) -> laravel::Result<Vec<Template>> {
    let word = projects::word(tx).await?;
    let mut written = reading::with_places(tx, document).await?;
    let versions: Vec<Ulid> = written.keys().copied().collect();
    let rows = gate.templates(tx, &versions, WORD).await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let text = written.remove(&row.version_id)?;
            let (places, unknown): (Vec<_>, Vec<_>) = word::places(&text)
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .partition(|place| known(place, &word).is_some());
            let asks = |of: &[&str]| {
                places
                    .iter()
                    .filter_map(|place| known(place, &word))
                    .any(|place| of.contains(&place))
            };
            let (asks_contact, asks_project) = (asks(&OF_CONTACT), asks(&OF_PROJECT));
            // A letter with a date alone is no letter to anyone.
            (asks_contact || asks_project).then(|| Template {
                id: row.id,
                title: row.title,
                folder: access::path_of(seen, row.folder_id),
                number: row.number,
                asks_contact,
                asks_project,
                places,
                unknown,
            })
        })
        .collect())
}

/// What someone chose for a new Document.
pub struct Wanted<'a> {
    pub name: &'a str,
    pub document_type: Option<Ulid>,
    pub folder: Option<Ulid>,
    pub contact: Chosen,
    pub project: Chosen,
}

/// Have a Document made from `template` for `user`, done by the worker.
/// Gives where to follow it: the Contact or the Project it is linked to.
///
/// # Errors
///
/// 404 for a template they cannot use, a form error for what does not fit,
/// or the database's error.
pub async fn start(
    tx: &mut Transaction<'_>,
    gate: &Gate,
    company: Ulid,
    user: i64,
    template: Ulid,
    wanted: Wanted<'_>,
) -> laravel::Result<(To, Ulid)> {
    let Some(template) = list(tx, gate, &[], Some(template)).await?.pop() else {
        laravel::abort!(404)
    };
    let mut errors = InvalidInput::new();
    let name: String = wanted.name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        errors.add("name".to_owned(), NAME_IT.to_owned());
    }
    // All that was left out is told at once.
    if wanted.document_type.is_none() {
        errors.add("document_type".to_owned(), NOT_OFFERED.to_owned());
    }
    if wanted.folder.is_none() {
        errors.add("folder".to_owned(), attaching::CHOOSE_FOLDER.to_owned());
    }
    let mut records = Vec::new();
    for (asked, chosen, record, type_field) in [
        (
            template.asks_contact,
            wanted.contact,
            "contact",
            "contact_link_type",
        ),
        (
            template.asks_project,
            wanted.project,
            "project",
            "project_link_type",
        ),
    ] {
        if !asked {
            continue;
        }
        match links::fitting(tx, &chosen).await? {
            Ok((link_type, id)) => records.push((chosen, link_type.id, id)),
            Err((at, why)) => {
                let field = if at == "id" { record } else { type_field };
                errors.add(field.to_owned(), why.to_owned());
                if at != "id" && chosen.id.as_ref().is_none_or(String::is_empty) {
                    errors.add(record.to_owned(), links::CHOOSE.to_owned());
                }
            }
        }
    }
    let first = records.first().map(|(chosen, ..)| chosen.clone());
    let Some(link) = first.filter(|_| errors.is_empty()) else {
        // Told together with what is wrong with the Folder or the type.
        return Err(errors.into());
    };
    let place = Place {
        document_type: wanted.document_type,
        folder: wanted.folder,
        link: Some(link),
        request: None,
    };
    attaching::check(tx, user, &place).await?;

    let says = says(tx, &template.places, &records).await?;
    let upload = str::ulid();
    let key = Folder::of(tx, company).await?.new_upload();
    let filename = format!("{name}.docx");
    let capture = Capture::now(Channel::Template);
    // The size is known once it is made. Nothing is in quarantine under this
    // name: the worker makes the file where it checks it.
    db::query!(
        tx,
        "INSERT INTO uploads (company_id, id, user_id, filename, mime_type, size_bytes, storage_key, s3_upload_id, status, channel, sent_from)
         VALUES ({company}, {upload}, {user}, {filename}, {WORD}, 0, {key}, '', 'quarantined', {capture.channel}, {capture.sent_from})"
    )
    .insert()
    .await?;
    attaching::keep(tx, company, user, upload, &place).await?;
    let second = records
        .get(1)
        .map(|(_, link_type, record)| (*link_type, *record));
    let (link_type, project) = second.unzip();
    let says = serde_json::to_value(says)?;
    db::query!(
        tx,
        "INSERT INTO upload_templates (company_id, upload_id, template_id, number, says, link_type_id, project_id)
         VALUES ({company}, {upload}, {template.id}, {template.number}, {says}, {link_type}, {project})"
    )
    .insert()
    .await?;
    // Sent once this is committed.
    ScanUpload {
        company_id: company,
        upload_id: upload,
    }
    .dispatch()
    .await?;
    let (chosen, _, record) = &records[0];
    Ok((chosen.to, *record))
}

/// What each of `places` will say, by its name as it is written.
async fn says(
    tx: &mut Transaction<'_>,
    places: &[String],
    records: &[(Chosen, Ulid, Ulid)],
) -> laravel::Result<BTreeMap<String, String>> {
    let word = projects::word(tx).await?;
    let mut has: BTreeMap<&str, Option<String>> = BTreeMap::new();
    for (chosen, _, record) in records {
        match chosen.to {
            To::Contact => {
                // Whoever can file may have a person's TIN (D-163).
                let card = contacts::find(tx, *record, true).await?.card;
                has.insert("contact.name", Some(card.name));
                has.insert("contact.address", card.address);
                has.insert("contact.tin", card.tin.as_deref().map(tin::formatted));
                has.insert("contact.email", card.email);
                has.insert("contact.phone", card.phone);
            }
            To::Project => {
                let card = projects::find(tx, *record).await?.card;
                has.insert("project.name", Some(card.name));
                has.insert("project.code", card.code);
            }
        }
    }
    let company: Option<String> =
        db::query!(tx, "SELECT name FROM companies WHERE id = app_company_id()")
            .scalar()
            .await?;
    has.insert("company.name", company);
    let today = details::today()?;
    has.insert("today", Some(today.strftime("%-d %B %Y").to_string()));
    Ok(places
        .iter()
        .filter_map(|place| {
            let says = has.get(known(place, &word)?).cloned().flatten();
            Some((place.clone(), says.unwrap_or_else(|| EMPTY.to_owned())))
        })
        .collect())
}

/// What the worker needs to make the file of an upload.
#[derive(db::FromRow)]
pub(crate) struct Making {
    pub template_id: Ulid,
    number: i32,
    #[db(json)]
    says: BTreeMap<String, String>,
    link_type_id: Option<Ulid>,
    project_id: Option<Ulid>,
    asked_at: Timestamp,
}

impl Making {
    /// The Project it is linked to besides the Contact.
    pub(crate) fn second_link(&self) -> Option<Chosen> {
        let (link_type, project) = self.link_type_id.zip(self.project_id)?;
        Some(Chosen {
            to: To::Project,
            id: Some(project.to_string()),
            link_type: Some(link_type.to_string()),
        })
    }
}

/// How to make the file of `upload`; none when someone sent it.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn making(
    tx: &mut Transaction<'_>,
    upload: Ulid,
) -> laravel::Result<Option<Making>> {
    db::query!(
        tx,
        "SELECT t.template_id, t.number, t.says, t.link_type_id, t.project_id, u.created_at AS asked_at
         FROM upload_templates t
         JOIN uploads u ON u.company_id = t.company_id AND u.id = t.upload_id
         WHERE t.upload_id = {upload}"
    )
    .select_one_as::<Making>()
    .await
}

/// Make the file at `to`, on the worker, for `user`, who must still be able
/// to open the template. The inner error is what they are told.
///
/// # Errors
///
/// Returns the database's error or storage's.
pub(crate) async fn make(
    storage: &Storage,
    company: Ulid,
    user: i64,
    making: &Making,
    to: &Path,
) -> laravel::Result<Result<Vec<u8>, &'static str>> {
    let found = crate::tenancy::within_for_worker(company, async |tx| {
        access::template(tx, user, making.template_id, making.number).await
    })
    .await?;
    let Some(original) = found else {
        return Ok(Err(GONE));
    };
    if original.size_bytes > LARGEST {
        return Ok(Err(word::TOO_LARGE));
    }
    let file = (original.storage_key.as_str(), original.sha256.as_str());
    if !reading::fetch(storage, file, to).await? {
        return Err(laravel::Error::msg("the template is not what was stored"));
    }
    let content = tokio::fs::read(to).await?;
    // Made again, it is the same to the last byte: an admin who accepts one
    // that was held accepts that content alone (D-193).
    let (says, asked_at) = (making.says.clone(), making.asked_at);
    tokio::task::spawn_blocking(move || fill(&content, &says, asked_at)).await?
}
