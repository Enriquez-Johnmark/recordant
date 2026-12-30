//! Facts (W14.12, D-222). Recording what a Document says of a Contact or a
//! Project, and changing it, is done on the Document's page and returns
//! there; the page of a Contact's or a Project's Facts shows what was true
//! on a day. `src/facts.rs` decides who may. Looking at that page is in the
//! Activity log, whether or not it shows anything (F14.23).

use laravel::auth::Authenticated;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::time::civil::Date;
use serde::Serialize;

use super::merges;
use crate::abilities::{self, Ability};
use crate::access;
use crate::fact_proposals;
use crate::facts::{self, Asked, Did, Typed};
use crate::links::To;
use crate::models::User;
use crate::{contacts, details, projects};

fn back(document: Ulid, status: &str) -> laravel::Result<Redirect> {
    inertia::flash("status", status)?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Valid(typed): Valid<Typed>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let did = facts::record(access.company, user.id, document, &typed).await?;
    let status = if did == Did::Restated {
        "Recorded already, so this page is now one more source of it."
    } else {
        "Fact recorded."
    };
    back(document, status)
}

/// Have AI look for the Facts its type usually says (W14.14, D-263).
pub async fn read(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    fact_proposals::ask(access.company, user.id, document).await?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

/// Refuse one of those it proposes (W14.15).
pub async fn refuse(
    user: Authenticated<User>,
    session: Session,
    Params((document, proposal)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    fact_proposals::refuse(access.company, user.id, document, proposal).await?;
    back(document, "Refused. It is not proposed again.")
}

pub async fn update(
    user: Authenticated<User>,
    session: Session,
    Params((document, fact)): Params<(Ulid, Ulid)>,
    Valid(typed): Valid<Typed>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    facts::correct(access.company, user.id, document, fact, &typed).await?;
    back(document, "Fact corrected.")
}

#[laravel::input]
#[validate(authenticated)]
pub struct Ending {
    #[serde(default)]
    #[validate(max_length(30))]
    until: Option<String>,
}

pub async fn end(
    user: Authenticated<User>,
    session: Session,
    Params((document, fact)): Params<(Ulid, Ulid)>,
    Valid(ending): Valid<Ending>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let until = ending.until.as_deref();
    facts::end(access.company, user.id, document, fact, until).await?;
    back(document, "Last day recorded.")
}

pub async fn destroy(
    user: Authenticated<User>,
    session: Session,
    Params((document, fact)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    facts::retract(access.company, user.id, document, fact).await?;
    back(document, "Fact taken back.")
}

/// The days asked about, as the address has them.
#[laravel::query]
pub struct Days {
    #[default]
    on: Option<String>,
    #[default]
    known: Option<String>,
}

/// A day of the years a Document may have; the address may say any other.
fn day(typed: Option<&str>) -> Option<Date> {
    let day: Date = typed?.parse().ok()?;
    details::YEARS.contains(&day.year()).then_some(day)
}

/// The Contact or Project the page is about.
#[derive(Serialize)]
struct Record {
    to: To,
    id: Ulid,
    name: String,
}

async fn page(
    user: i64,
    session: &Session,
    about: (To, Ulid),
    days: &Days,
) -> laravel::Result<Response> {
    let access = abilities::require(session, user, Ability::Use).await?;
    if let Some(there) = merges::moved(access.company, about, "/facts").await? {
        return Ok(there);
    }
    let today = details::today()?;
    let looks_back = facts::may_look_back(access.abilities);
    let known = day(days.known.as_deref()).filter(|known| *known < today);
    if known.is_some() && !looks_back {
        // Refused and logged as any other export is (PD-03).
        access
            .abilities
            .require(Ability::Export, user, access.company)
            .await?;
    }
    let on = day(days.on.as_deref()).unwrap_or(today);
    let (record, of_record) = access::within(access.company, user, async |tx, gate| {
        let name = match about.0 {
            To::Contact => contacts::find(tx, about.1, false).await?.card.name,
            To::Project => projects::find(tx, about.1).await?.card.name,
        };
        let asked = Asked { on, known };
        let found = facts::of_record(tx, gate, about, asked, looks_back).await?;
        facts::looked(tx, access.company, user, about).await?;
        let record = Record {
            to: about.0,
            id: about.1,
            name,
        };
        Ok((record, found))
    })
    .await?;
    Ok(inertia::render(
        "facts/Index",
        props! {
            record,
            facts => of_record.facts,
            more => of_record.more,
            on,
            known,
            today,
            looks_back,
        },
    )
    .into_response())
}

pub async fn of_contact(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Query(days): Query<Days>,
) -> laravel::Result<Response> {
    page(user.id, &session, (To::Contact, id), &days).await
}

pub async fn of_project(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Query(days): Query<Days>,
) -> laravel::Result<Response> {
    page(user.id, &session, (To::Project, id), &days).await
}
