//! Support access (W9.1, D-234): the page on which a company's admins let our
//! staff in and end it again (403 for anyone else there), and the one in our
//! console where our staff ask, go in and leave. `src/support.rs` decides.

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::invalid;

use crate::abilities::{self, Ability};
use crate::alerts::{self, Alerts};
use crate::http::middleware::SUPPORT_PAGE;
use crate::models::User;
use crate::reentry;
use crate::support::{self, Asking, By, Given, HOURS, HOURS_TO_ANSWER, MOST_HOURS};

const COMPANY_PAGE: &str = "/support-access";

/// The company `user` runs.
async fn company(session: &Session, user: i64) -> laravel::Result<Ulid> {
    Ok(abilities::require(session, user, Ability::Admin)
        .await?
        .company)
}

pub async fn show(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let company = company(&session, user.id).await?;
    let (requests, folders) = support::of_company(company, user.id).await?;
    Ok(inertia::render(
        "support-access/Index",
        props! { requests, folders, on => support::on(), hours_to_answer => HOURS_TO_ANSWER },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct Approval {
    #[validate(between(1, 24))]
    hours: i16,
    #[serde(default)]
    downloads: bool,
    #[serde(default)]
    #[validate(max_items(1000))]
    folders: Vec<Ulid>,
}

pub async fn approve(
    user: Authenticated<User>,
    session: Session,
    Params(access): Params<Ulid>,
    Valid(form): Valid<Approval>,
) -> laravel::Result<Redirect> {
    let company = company(&session, user.id).await?;
    let reentered = reentry::require(&session)?;
    let given = Given {
        hours: form.hours,
        downloads: form.downloads,
        folders: &form.folders,
    };
    support::approve(&reentered, company, user.id, access, given).await?;
    back(
        COMPANY_PAGE,
        "They can look now. You can end it at any moment.",
    )
}

pub async fn refuse(
    user: Authenticated<User>,
    session: Session,
    Params(access): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let company = company(&session, user.id).await?;
    support::refuse(company, user.id, access).await?;
    back(COMPANY_PAGE, "Request refused. Nobody was let in.")
}

pub async fn end(
    user: Authenticated<User>,
    session: Session,
    Params(access): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let company = company(&session, user.id).await?;
    support::end(company, access, By::Admin(user.id)).await?;
    back(COMPANY_PAGE, "Access ended.")
}

/// Our staff's page. The companies to choose from are the active ones.
pub async fn console(staff: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let companies = support::companies().await?;
    Ok(inertia::render(
        "console/Support",
        props! {
            requests => support::all(staff.id).await?,
            companies,
            on => support::on(),
            inside => support::visit(&session, staff.id).await?.map(|visit| visit.access),
            hours => HOURS,
            most_hours => MOST_HOURS,
        },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct Request {
    #[validate(required, max_length(40))]
    ticket: String,
    #[validate(required, max_length(500))]
    reason: String,
    #[validate(between(1, 24))]
    hours: i16,
    #[serde(default)]
    downloads: bool,
    #[serde(default)]
    emergency: bool,
}

pub async fn ask(
    staff: Authenticated<User>,
    Params(company): Params<Ulid>,
    Valid(form): Valid<Request>,
) -> laravel::Result<Redirect> {
    let asking = Asking {
        emergency: form.emergency,
        ticket: form.ticket.trim(),
        reason: form.reason.trim(),
        hours: form.hours,
        downloads: form.downloads,
    };
    support::ask(company, staff.id, asking).await?;
    back(
        SUPPORT_PAGE,
        if form.emergency {
            "Someone else of our staff has to approve this now."
        } else {
            "Asked. The company\u{2019}s admins got an email."
        },
    )
}

pub async fn end_own(
    staff: Authenticated<User>,
    session: Session,
    Params((company, access)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Redirect> {
    support::end(company, access, By::Staff(staff.id)).await?;
    let inside = support::visit(&session, staff.id).await?;
    if inside.is_none() {
        support::leave(&session);
    }
    back(SUPPORT_PAGE, "It is over.")
}

pub async fn second(
    staff: Authenticated<User>,
    session: Session,
    alerts: Section<Alerts>,
    Params((company, access)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Redirect> {
    let reentered = reentry::require(&session)?;
    support::second(&reentered, company, staff.id, access).await?;
    // The scheduler asks again, so one that fails here is told a little later.
    if let Err(error) = alerts::look_at_emergencies(&alerts.to).await {
        laravel::report(error);
    }
    back(
        SUPPORT_PAGE,
        "Approved for one hour. The company\u{2019}s admins got an email.",
    )
}

pub async fn enter(
    staff: Authenticated<User>,
    session: Session,
    Params(access): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let reentered = reentry::require(&session)?;
    if support::enter(&reentered, &session, staff.id, access)
        .await?
        .is_none()
    {
        invalid!(support => "This access does not last any more.");
    }
    Ok(Redirect::to("/folders"))
}

pub async fn leave(_staff: Authenticated<User>, session: Session) -> laravel::Result<Redirect> {
    support::leave(&session);
    Ok(Redirect::to(SUPPORT_PAGE))
}

fn back(page: &str, said: &str) -> laravel::Result<Redirect> {
    inertia::flash("status", said)?;
    Ok(Redirect::to(page.to_owned()))
}
