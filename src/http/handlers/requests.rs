//! The Requests page (W10.3, D-231): what someone is asked for and what they
//! asked for; and asking for a Document on the page of a Contact or a
//! Project, cancelling that, and which checklist the page has.
//! `src/requests.rs` and `src/checklists.rs` decide who may.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;

use crate::abilities::{self, Ability};
use crate::approvals;
use crate::checklists;
use crate::fact_proposals;
use crate::links::To;
use crate::models::User;
use crate::requests::{self, Wanted};

pub async fn index(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let requests = requests::of_person(access.company, user.id).await?;
    // What waits for their approval (W10.1, D-233).
    let to_approve = approvals::waiting_for(access.company, user.id).await?;
    // The Facts AI proposes, of what they can record on (W14.15).
    let to_check = fact_proposals::to_check(access.company, user.id).await?;
    Ok(inertia::render(
        "requests/Index",
        props! { to_check => to_check, to_approve => to_approve, to_do => requests.to_do, asked => requests.asked },
    ))
}

pub async fn ask_for_contact(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(form): Valid<Wanted>,
) -> laravel::Result<Redirect> {
    ask(&user, &session, (To::Contact, id), &form).await
}

pub async fn ask_for_project(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(form): Valid<Wanted>,
) -> laravel::Result<Redirect> {
    ask(&user, &session, (To::Project, id), &form).await
}

async fn ask(
    user: &User,
    session: &Session,
    record: (To, Ulid),
    form: &Wanted,
) -> laravel::Result<Redirect> {
    let access = abilities::require(session, user.id, Ability::Use).await?;
    requests::ask(access.company, (user.id, access.abilities), record, form).await?;
    inertia::flash("status", "Request sent.")?;
    Ok(Redirect::to(page_of(record)))
}

/// It is cancelled on a page of its Contact or Project or on the Requests
/// page, and goes back to where that was.
pub async fn cancel(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    requests::cancel(access.company, (user.id, access.abilities), id).await?;
    inertia::flash("status", "Request cancelled.")?;
    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
pub struct Given {
    /// Empty for none.
    #[serde(default)]
    #[validate(max_length(26))]
    checklist: Option<String>,
}

pub async fn give_contact(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(form): Valid<Given>,
) -> laravel::Result<Redirect> {
    give(&user, &session, (To::Contact, id), &form).await
}

pub async fn give_project(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(form): Valid<Given>,
) -> laravel::Result<Redirect> {
    give(&user, &session, (To::Project, id), &form).await
}

async fn give(
    user: &User,
    session: &Session,
    record: (To, Ulid),
    form: &Given,
) -> laravel::Result<Redirect> {
    let access = abilities::require(session, user.id, Ability::Use).await?;
    let by = (user.id, access.abilities);
    checklists::give(access.company, by, record, form.checklist.as_deref()).await?;
    inertia::flash("status", "Checklist saved.")?;
    Ok(Redirect::to(page_of(record)))
}

fn page_of((to, record): (To, Ulid)) -> String {
    match to {
        To::Contact => format!("/contacts/{record}"),
        To::Project => format!("/projects/{record}"),
    }
}
