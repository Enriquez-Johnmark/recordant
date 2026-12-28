//! The Checklists page (W10.3, D-231), for company admins: the lists of
//! Document types a Contact or a Project should have. No password re-entry:
//! a list changes nobody's access.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use serde::Serialize;

use crate::abilities::{self, Ability};
use crate::checklists::{self, Sent};
use crate::models::User;
use crate::{document_types, tenancy};

#[derive(Serialize)]
struct Offered {
    id: Ulid,
    name: String,
}

pub async fn index(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let (checklists, offered) = tenancy::within(access.company, async |tx| {
        Ok((
            checklists::all(tx).await?,
            document_types::offered(tx).await?,
        ))
    })
    .await?;
    let types: Vec<Offered> = offered
        .into_iter()
        .map(|one| Offered {
            id: one.id,
            name: one.name,
        })
        .collect();
    Ok(inertia::render(
        "checklists/Index",
        props! { checklists => checklists, document_types => types },
    ))
}

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<Sent>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    checklists::add(access.company, user.id, &form).await?;
    inertia::flash("status", "Checklist added.")?;
    Ok(Redirect::to("/checklists"))
}

pub async fn update(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(form): Valid<Sent>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    checklists::change(access.company, user.id, id, &form).await?;
    inertia::flash("status", "Checklist saved.")?;
    Ok(Redirect::to("/checklists"))
}

pub async fn destroy(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let name = checklists::delete(access.company, user.id, id).await?;
    inertia::flash("status", format!("Checklist “{name}” deleted."))?;
    Ok(Redirect::to("/checklists"))
}
