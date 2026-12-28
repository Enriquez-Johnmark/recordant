//! The Legal holds page (W11.2, D-235): a company's admins place a hold,
//! put more on it and release it. `src/holds.rs` decides.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use serde::Serialize;

use crate::abilities::{self, Ability};
use crate::access::{self, Level};
use crate::holds::{self, Chosen, Typed, What};
use crate::models::User;
use crate::reentry;

const PAGE: &str = "/legal-holds";

/// The company `user` runs.
async fn company(session: &Session, user: i64) -> laravel::Result<Ulid> {
    Ok(abilities::require(session, user, Ability::Admin)
        .await?
        .company)
}

#[laravel::query]
pub struct Showing {
    /// The Document a new hold is to be placed on.
    document: Option<String>,
}

#[derive(Serialize)]
struct Choice {
    id: Ulid,
    name: String,
}

pub async fn show(
    user: Authenticated<User>,
    session: Session,
    Query(showing): Query<Showing>,
) -> laravel::Result<Page> {
    let company = company(&session, user.id).await?;
    let holds = holds::all(company, user.id).await?;
    let wanted = showing
        .document
        .and_then(|id| id.trim().parse::<Ulid>().ok());
    let (folders, document) = access::within(company, user.id, async |tx, gate| {
        let folders: Vec<Choice> = access::folders(tx, user.id, Level::View)
            .await?
            .into_iter()
            .map(|folder| Choice {
                id: folder.id,
                name: folder.path,
            })
            .collect();
        let Some(id) = wanted else {
            return Ok((folders, None));
        };
        gate.document(tx, id, Level::View).await?;
        let details = access::details(tx, id).await?;
        Ok((
            folders,
            details.map(|details| Choice {
                id,
                name: details.title,
            }),
        ))
    })
    .await?;
    Ok(inertia::render(
        "legal-holds/Index",
        props! { holds, folders, document },
    ))
}

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Valid(typed): Valid<Typed>,
) -> laravel::Result<Redirect> {
    let company = company(&session, user.id).await?;
    holds::place(company, user.id, &typed).await?;
    inertia::flash(
        "status",
        "Hold placed. Nothing on it can be deleted until an admin releases it.",
    )?;
    Ok(Redirect::to(PAGE))
}

/// From this page, or from the page of a Document that is put on it.
pub async fn extend(
    user: Authenticated<User>,
    session: Session,
    Params(hold): Params<Ulid>,
    Valid(chosen): Valid<Chosen>,
) -> laravel::Result<Redirect> {
    let company = company(&session, user.id).await?;
    let id = chosen.id.as_deref();
    holds::extend(company, user.id, hold, (chosen.what, id)).await?;
    inertia::flash("status", "Added to the hold.")?;
    Ok(Redirect::to(match (chosen.what, id) {
        (What::Document, Some(id)) => format!("/documents/{}", id.trim()),
        _ => PAGE.to_owned(),
    }))
}

#[laravel::input]
#[validate(authenticated)]
pub struct Release {
    #[serde(default)]
    #[validate(max_length(4000))]
    reason: Option<String>,
}

pub async fn release(
    user: Authenticated<User>,
    session: Session,
    Params(hold): Params<Ulid>,
    Valid(form): Valid<Release>,
) -> laravel::Result<Redirect> {
    let company = company(&session, user.id).await?;
    let reentered = reentry::require(&session)?;
    holds::release(&reentered, company, user.id, hold, form.reason.as_deref()).await?;
    inertia::flash("status", "Hold released.")?;
    Ok(Redirect::to(PAGE))
}
