//! The Link types page (W6.3, D-179): a company admin sees every type a Link
//! can have, retired ones too, and adds, renames, retires and brings back.
//! Admins only (403 for anyone else); another company's type is not found
//! (404). No password re-entry: a type changes nobody's access. The page
//! never says how many Documents have one, as some may be closed to the
//! admin (D-056).

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;

use crate::abilities::{self, Ability};
use crate::models::User;
use crate::{links, tenancy};

pub async fn index(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let types = tenancy::within(access.company, async |tx| links::types(tx).await).await?;
    Ok(inertia::render(
        "link-types/Index",
        props! { link_types => types },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewType {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    for_contacts: bool,
    #[serde(default)]
    for_projects: bool,
}

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<NewType>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let name = links::add_type(
        access.company,
        user.id,
        form.name.as_deref(),
        form.for_contacts,
        form.for_projects,
    )
    .await?;
    inertia::flash("status", format!("Link type “{name}” added."))?;
    Ok(Redirect::to("/link-types"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct Renaming {
    #[serde(default)]
    name: Option<String>,
}

pub async fn update(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(form): Valid<Renaming>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    links::rename_type(access.company, user.id, id, form.name.as_deref()).await?;
    inertia::flash("status", "Link type renamed.")?;
    Ok(Redirect::to("/link-types"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct Retirement {
    #[validate(required, one_of("yes", "no"))]
    retired: String,
}

pub async fn retire(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
    Valid(form): Valid<Retirement>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let retired = form.retired == "yes";
    links::retire_type(access.company, user.id, id, retired).await?;
    inertia::flash(
        "status",
        if retired {
            "Link type retired. It is no longer offered."
        } else {
            "Link type brought back. It is offered again."
        },
    )?;
    Ok(Redirect::to("/link-types"))
}
