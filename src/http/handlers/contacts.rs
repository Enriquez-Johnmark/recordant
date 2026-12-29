//! Contacts (W6.1, D-163): the list, a Contact's page, adding and changing
//! one, and, for company admins, deleting, restoring and importing a CSV
//! file. Everyone who works in the company sees them; who may change them
//! is `contacts::may_change`, and a person's TIN is given only to those.

use laravel::auth::Authenticated;
use laravel::db::Transaction;
use laravel::http::UploadedFile;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use serde::Serialize;

use super::files::Files;
use super::merges;
use crate::abilities::{self, Ability};
use crate::access;
use crate::activity::{self, DocumentEntry};
use crate::contact_import::{self, Choice, Preview};
use crate::contacts::{self, Asked, Kind, Listed, Role, Sent, SentPerson};
use crate::links::To;
use crate::models::User;
use crate::{projects, tenancy};

/// How many Activity log entries a Contact's page shows at first, and how
/// many "Show more" adds.
const ENTRIES: i64 = 20;
/// The most it shows.
const MOST_ENTRIES: i64 = 1000;
/// How many of its Projects a Contact's page shows.
const PROJECTS: i64 = 10;

/// The list's address. What does not fit is passed over.
#[laravel::query]
pub struct Showing {
    q: Option<String>,
    kind: Option<String>,
    role: Option<String>,
    page: Option<String>,
}

impl Showing {
    /// The page asked for.
    pub(super) fn page(&self) -> i64 {
        page_number(self.page.as_deref())
    }

    pub(super) fn asked(&self) -> Asked {
        Asked {
            q: searched(self.q.as_deref()),
            kind: self.kind.as_deref().and_then(Kind::from_name),
            role: match self.role.as_deref() {
                Some("client") => Some(Role::Client),
                Some("supplier") => Some(Role::Supplier),
                _ => None,
            },
        }
    }
}

/// What a search box holds, tidy; none when it is blank or no name has it.
pub(super) fn searched(text: Option<&str>) -> Option<String> {
    text.map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|text| !text.is_empty() && !text.contains('\0') && text.chars().count() <= 200)
}

/// The page a list's address asks for: far enough for any company, and
/// never past what the database counts.
pub(super) fn page_number(page: Option<&str>) -> i64 {
    page.and_then(|page| page.parse::<i64>().ok())
        .unwrap_or(1)
        .clamp(1, 1_000_000)
}

#[derive(Serialize)]
struct Panel {
    asked: Asked,
    contacts: Vec<Listed>,
    page: i64,
    per_page: i64,
    total: i64,
    /// Whether the company has any Contact at all.
    any: bool,
}

pub async fn index(
    user: Authenticated<User>,
    session: Session,
    Query(showing): Query<Showing>,
) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let asked = showing.asked();
    let page = showing.page();
    let (panel, can_change) = tenancy::within(access.company, async |tx| {
        let can_change = contacts::may_change(tx, user.id, access.abilities).await?;
        let (mut page, (mut found, mut total)) =
            (page, contacts::list(tx, &asked, can_change, page).await?);
        if found.is_empty() && page > 1 {
            // Past the end: a page of the list that is gone.
            page = 1;
            (found, total) = contacts::list(tx, &asked, can_change, page).await?;
        }
        let any = total > 0
            || contacts::list(tx, &Asked::default(), can_change, 1)
                .await?
                .1
                > 0;
        let panel = Panel {
            asked,
            contacts: found,
            page,
            per_page: contacts::PER_PAGE,
            total,
            any,
        };
        Ok((panel, can_change))
    })
    .await?;
    Ok(inertia::render(
        "contacts/Index",
        props! { panel, can_change },
    ))
}

#[laravel::query]
pub struct Finding {
    q: Option<String>,
}

/// The Contacts a form can choose from by part of a name (W6.2).
pub async fn find(
    user: Authenticated<User>,
    session: Session,
    Query(finding): Query<Finding>,
) -> laravel::Result<Json<Vec<contacts::Choice>>> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let text = searched(finding.q.as_deref()).unwrap_or_default();
    let found = tenancy::within(access.company, async |tx| {
        contacts::choices(tx, &text).await
    })
    .await?;
    Ok(Json(found))
}

#[laravel::query]
pub struct Entries {
    entries: Option<String>,
    /// The page of its Documents, and the Document type they are narrowed to
    /// (W6.4).
    documents: Option<String>,
    #[serde(rename = "type")]
    document_type: Option<String>,
}

impl Entries {
    pub(super) fn documents(&self) -> (Option<Ulid>, i64) {
        let document_type = self.document_type.as_deref();
        (
            document_type.and_then(|id| id.parse().ok()),
            page_number(self.documents.as_deref()),
        )
    }

    pub(super) fn limit(&self) -> i64 {
        self.entries
            .as_deref()
            .and_then(|entries| entries.parse::<i64>().ok())
            .unwrap_or(ENTRIES)
            .clamp(ENTRIES, MOST_ENTRIES)
    }
}

/// The history on a Contact's or a Project's page.
#[derive(Serialize)]
pub(super) struct Activity {
    entries: Vec<DocumentEntry>,
    /// How many to ask for next; none when these are all.
    more: Option<i64>,
}

impl Activity {
    /// The newest `limit` entries about the `subject` with this id.
    pub(super) async fn of(
        tx: &mut Transaction<'_>,
        subject: &'static str,
        id: Ulid,
        limit: i64,
    ) -> laravel::Result<Self> {
        let mut entries = activity::of_record(tx, subject, id, limit + 1).await?;
        let more = i64::try_from(entries.len())? > limit;
        entries.truncate(usize::try_from(limit)?);
        let more = (more && limit < MOST_ENTRIES).then_some(limit + ENTRIES);
        Ok(Self { entries, more })
    }
}

/// A Contact's Projects, for its page: the first few, those not closed
/// before the closed ones, and how many there are.
#[derive(Serialize)]
struct Projects {
    projects: Vec<projects::Listed>,
    total: i64,
}

pub async fn show(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Query(showing): Query<Entries>,
) -> laravel::Result<Response> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    if let Some(there) = merges::moved(access.company, (To::Contact, id), "").await? {
        return Ok(there);
    }
    let limit = showing.limit();
    let user = user.id;
    let (contact, merged, projects, activity, files) =
        access::within(access.company, user, async |tx, gate| {
            let can_change = contacts::may_change(tx, user, access.abilities).await?;
            let contact = contacts::find(tx, id, can_change).await?;
            let merged = contacts::merged(tx, id, can_change).await?;
            let its = projects::Asked {
                contact: Some(id),
                status: projects::Shown::All,
                q: None,
            };
            let (projects, total) = projects::list(tx, &its, 1, PROJECTS).await?;
            let activity = if can_change {
                Some(Activity::of(tx, "contact", id, limit).await?)
            } else {
                None
            };
            let files = Files::of(
                tx,
                gate,
                (user, access.abilities),
                (To::Contact, id),
                showing.documents(),
            )
            .await?;
            Ok((
                contact,
                merged,
                Projects { projects, total },
                activity,
                files,
            ))
        })
        .await?;
    let can_change = activity.is_some();
    Ok(inertia::render(
        "contacts/Show",
        props! {
            contact => contact,
            // The duplicates that were merged into it (W14.13).
            merged => merged,
            projects => projects,
            documents => files.documents,
            attach => files.attach,
            arriving => files.arriving,
            checklist => files.checklist,
            // The open ones (W10.3); left out by name, as the log is.
            if let Some(requests) = files.requests {
                requests => requests,
            }
            can_change => can_change,
            // Left out by name, so nothing tells the others of a log.
            if let Some(activity) = activity {
                activity => activity,
            }
        },
    )
    .into_response())
}

#[laravel::input]
pub struct PersonForm {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    job: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    phone: Option<String>,
}

/// A Contact as its form sends it. What fits is `contacts::checked`'s to
/// say, for the form and the import alike.
#[laravel::input]
#[validate(authenticated)]
pub struct ContactForm {
    /// The revision the form was drawn from; none for a new Contact.
    #[serde(default)]
    pub(super) revision: Option<i32>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    client: bool,
    #[serde(default)]
    supplier: bool,
    #[serde(default)]
    tin: Option<String>,
    #[serde(default)]
    address: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    phone: Option<String>,
    #[serde(default)]
    people: Vec<PersonForm>,
    /// Save although the name or TIN is already there.
    #[serde(default)]
    pub(super) anyway: bool,
}

impl ContactForm {
    pub(super) fn sent(&self) -> Sent<'_> {
        Sent {
            name: self.name.as_deref(),
            kind: self.kind.as_deref().and_then(Kind::from_name),
            client: self.client,
            supplier: self.supplier,
            tin: self.tin.as_deref(),
            address: self.address.as_deref(),
            email: self.email.as_deref(),
            phone: self.phone.as_deref(),
            people: self
                .people
                .iter()
                .map(|person| SentPerson {
                    name: person.name.as_deref(),
                    job: person.job.as_deref(),
                    email: person.email.as_deref(),
                    phone: person.phone.as_deref(),
                })
                .collect(),
        }
    }
}

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<ContactForm>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let by = (user.id, access.abilities);
    let id = contacts::add(access.company, by, &form.sent(), form.anyway).await?;
    inertia::flash("status", "Contact added.")?;
    Ok(Redirect::to(format!("/contacts/{id}")))
}

pub async fn update(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(form): Valid<ContactForm>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let by = (user.id, access.abilities);
    // Without a revision the form is no page of ours: treat it as an old one.
    let revision = form.revision.unwrap_or_default();
    contacts::change(access.company, by, id, revision, &form.sent(), form.anyway).await?;
    inertia::flash("status", "Contact saved.")?;
    Ok(Redirect::to(format!("/contacts/{id}")))
}

pub async fn destroy(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let name = contacts::set_deleted(access.company, user.id, id, true).await?;
    inertia::flash(
        "status",
        format!("“{name}” deleted. You can restore it from Deleted Contacts."),
    )?;
    Ok(Redirect::to("/contacts"))
}

pub async fn deleted(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let contacts = tenancy::within(access.company, async |tx| contacts::deleted(tx).await).await?;
    Ok(inertia::render("contacts/Deleted", props! { contacts }))
}

pub async fn restore(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let name = contacts::set_deleted(access.company, user.id, id, false).await?;
    inertia::flash("status", format!("“{name}” restored."))?;
    Ok(Redirect::to("/contacts/deleted"))
}

pub async fn import_page(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    abilities::require(&session, user.id, Ability::Admin).await?;
    Ok(inertia::render(
        "contacts/Import",
        props! { columns => contact_import::COLUMNS },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct FileToCheck {
    #[validate(required, extensions("csv"), max_kilobytes(2048))]
    file: UploadedFile,
}

pub async fn check_import(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<FileToCheck>,
) -> laravel::Result<Json<Preview>> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let file = form.file.bytes().await?;
    Ok(Json(contact_import::check(access.company, &file).await?))
}

#[laravel::input]
#[validate(authenticated)]
pub struct FileToImport {
    #[validate(required, extensions("csv"), max_kilobytes(2048))]
    file: UploadedFile,
    /// What to do with rows already there; asked for only when there are any.
    #[serde(default)]
    #[validate(one_of("skip", "add"))]
    already_there: Option<String>,
}

pub async fn import(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<FileToImport>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let choice = form.already_there.as_deref().map(|choice| match choice {
        "add" => Choice::AddAnyway,
        _ => Choice::Skip,
    });
    let file = form.file.bytes().await?;
    let (added, skipped) = contact_import::import(access.company, user.id, &file, choice).await?;
    let mut status = match added {
        1 => "1 Contact imported.".to_owned(),
        _ => format!("{added} Contacts imported."),
    };
    if skipped > 0 {
        status.push_str(&format!(" {skipped} skipped: already there."));
    }
    inertia::flash("status", status)?;
    Ok(Redirect::to("/contacts"))
}
