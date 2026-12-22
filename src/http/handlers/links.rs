//! A Document's Links to Contacts and Projects (W6.3, D-179): adding one and
//! removing one, each returning to the Document's page. `src/links.rs`
//! decides who may.

use laravel::auth::Authenticated;
use laravel::inertia;
use laravel::prelude::*;
use laravel::str::Ulid;

use crate::abilities::{self, Ability};
use crate::links::{self, Chosen};
use crate::models::User;

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Valid(chosen): Valid<Chosen>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    links::add(access.company, user.id, document, &chosen).await?;
    inertia::flash("status", "Link added.")?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

pub async fn destroy(
    user: Authenticated<User>,
    session: Session,
    Params((document, link)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    links::remove(access.company, user.id, document, link).await?;
    inertia::flash("status", "Link removed.")?;
    Ok(Redirect::to(format!("/documents/{document}")))
}
