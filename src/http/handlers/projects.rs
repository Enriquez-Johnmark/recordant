//! Projects (W6.2, D-164): the list, a Project's page, adding and changing
//! one, and, for company admins, deleting, restoring and choosing the word
//! for them. Everyone who works in the company sees them; who may change
//! them is `contacts::may_change`, as for Contacts.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use serde::Serialize;

use super::contacts::{Activity, Entries, page_number, searched};
use super::files::Files;
use super::merges;
use crate::abilities::{self, Ability};
use crate::access;
use crate::links::To;
use crate::models::User;
use crate::projects::{self, Asked, Listed, Sent, Shown};
use crate::{contacts, details, tenancy};

/// The list's address. What does not fit is passed over.
#[laravel::query]
pub struct Showing {
    q: Option<String>,
    status: Option<String>,
    contact: Option<String>,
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
            status: Shown::from_name(self.status.as_deref()),
            contact: self.contact.as_deref().and_then(|id| id.parse().ok()),
        }
    }
}

#[derive(Serialize)]
struct Panel {
    asked: Asked,
    /// The name of the Contact asked for.
    contact: Option<String>,
    projects: Vec<Listed>,
    page: i64,
    per_page: i64,
    total: i64,
    /// Whether the company has any Project at all, closed ones too.
    any: bool,
}

pub async fn index(
    user: Authenticated<User>,
    session: Session,
    Query(showing): Query<Showing>,
) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let mut asked = showing.asked();
    let page = showing.page();
    let (panel, can_change) = tenancy::within(access.company, async |tx| {
        let can_change = contacts::may_change(tx, user.id, access.abilities).await?;
        let contact = match asked.contact {
            Some(id) => contacts::name_of(tx, id).await?,
            None => None,
        };
        if contact.is_none() {
            // None of this company's: as if it had not been asked for.
            asked.contact = None;
        }
        let per_page = projects::PER_PAGE;
        let (mut page, (mut found, mut total)) =
            (page, projects::list(tx, &asked, page, per_page).await?);
        if found.is_empty() && page > 1 {
            // Past the end: a page of the list that is gone.
            page = 1;
            (found, total) = projects::list(tx, &asked, page, per_page).await?;
        }
        let all = Asked {
            status: Shown::All,
            ..Asked::default()
        };
        let any = total > 0 || projects::list(tx, &all, 1, 1).await?.1 > 0;
        let panel = Panel {
            asked,
            contact,
            projects: found,
            page,
            per_page,
            total,
            any,
        };
        Ok((panel, can_change))
    })
    .await?;
    let today = details::today()?;
    Ok(inertia::render(
        "projects/Index",
        props! { panel, can_change, today },
    ))
}

#[laravel::query]
pub struct Finding {
    q: Option<String>,
}

/// The Projects a Link can point to: the first ten whose name or code holds
/// what was typed, for the form that asks as the person types (W6.3).
pub async fn find(
    user: Authenticated<User>,
    session: Session,
    Query(finding): Query<Finding>,
) -> laravel::Result<Json<Vec<projects::Choice>>> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let text = searched(finding.q.as_deref()).unwrap_or_default();
    let found = tenancy::within(access.company, async |tx| {
        projects::choices(tx, &text).await
    })
    .await?;
    Ok(Json(found))
}

pub async fn show(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Query(showing): Query<Entries>,
) -> laravel::Result<Response> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    if let Some(there) = merges::moved(access.company, (To::Project, id), "").await? {
        return Ok(there);
    }
    let user = user.id;
    let (project, merged, activity, files) =
        access::within(access.company, user, async |tx, gate| {
            let project = projects::find(tx, id).await?;
            let merged = projects::merged(tx, id).await?;
            let activity = if contacts::may_change(tx, user, access.abilities).await? {
                Some(Activity::of(tx, "project", id, showing.limit()).await?)
            } else {
                None
            };
            let files = Files::of(
                tx,
                gate,
                (user, access.abilities),
                (To::Project, id),
                showing.documents(),
            )
            .await?;
            Ok((project, merged, activity, files))
        })
        .await?;
    let can_change = activity.is_some();
    let today = details::today()?;
    Ok(inertia::render(
        "projects/Show",
        props! {
            project => project,
            // The duplicates that were merged into it (W14.13).
            merged => merged,
            documents => files.documents,
            attach => files.attach,
            arriving => files.arriving,
            checklist => files.checklist,
            // The open ones (W10.3); left out by name, as the log is.
            if let Some(requests) = files.requests {
                requests => requests,
            }
            can_change => can_change,
            today => today,
            // The history, for those who may change it.
            activity => activity,
        },
    )
    .into_response())
}

/// A Project as its form sends it. What fits is `src/projects.rs`'s to say.
#[laravel::input]
#[validate(authenticated)]
pub struct ProjectForm {
    /// The revision the form was drawn from; none for a new Project.
    #[serde(default)]
    pub(super) revision: Option<i32>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    contact: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    starts_on: Option<String>,
    #[serde(default)]
    ends_on: Option<String>,
    /// Save although one with this name and Contact is already there.
    #[serde(default)]
    pub(super) anyway: bool,
}

impl ProjectForm {
    pub(super) fn sent(&self) -> Sent<'_> {
        Sent {
            name: self.name.as_deref(),
            code: self.code.as_deref(),
            contact: self.contact.as_deref(),
            status: self.status.as_deref(),
            starts_on: self.starts_on.as_deref(),
            ends_on: self.ends_on.as_deref(),
        }
    }
}

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<ProjectForm>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let by = (user.id, access.abilities);
    let id = projects::add(access.company, by, &form.sent(), form.anyway).await?;
    inertia::flash("status", "Added.")?;
    Ok(Redirect::to(format!("/projects/{id}")))
}

pub async fn update(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(form): Valid<ProjectForm>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let by = (user.id, access.abilities);
    // Without a revision the form is no page of ours: treat it as an old one.
    let revision = form.revision.unwrap_or_default();
    projects::change(access.company, by, id, revision, &form.sent(), form.anyway).await?;
    inertia::flash("status", "Saved.")?;
    Ok(Redirect::to(format!("/projects/{id}")))
}

pub async fn destroy(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let name = projects::delete(access.company, user.id, id).await?;
    inertia::flash(
        "status",
        format!("“{name}” deleted. You can restore it from the deleted ones."),
    )?;
    Ok(Redirect::to("/projects"))
}

pub async fn deleted(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let projects = tenancy::within(access.company, async |tx| projects::deleted(tx).await).await?;
    Ok(inertia::render("projects/Deleted", props! { projects }))
}

#[laravel::input]
#[validate(authenticated)]
pub struct RestoreForm {
    /// Whether it comes back with `code` in place of its own, which another
    /// may have by now. The framework reads a blank as not sent, so blank
    /// for no code cannot say this itself.
    #[serde(default)]
    another_code: bool,
    #[serde(default)]
    code: Option<String>,
}

pub async fn restore(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(form): Valid<RestoreForm>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let code = form
        .another_code
        .then(|| form.code.as_deref().unwrap_or_default());
    let name = projects::restore(access.company, user.id, id, code).await?;
    inertia::flash("status", format!("“{name}” restored."))?;
    Ok(Redirect::to("/projects/deleted"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct WordForm {
    #[serde(default)]
    one: Option<String>,
    #[serde(default)]
    many: Option<String>,
}

/// Choose what the company calls its Projects.
pub async fn rename(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<WordForm>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let word = projects::rename(
        access.company,
        user.id,
        form.one.as_deref(),
        form.many.as_deref(),
    )
    .await?;
    inertia::flash(
        "status",
        format!("They are now called {} everywhere.", word.many),
    )?;
    Ok(Redirect::to("/projects"))
}
