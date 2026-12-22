//! Saved filters of the Folder list (W2.12, D-160): anyone who works in the
//! company saves what the list's address asks for, private at first, and
//! may share it with everyone there. Its owner, or an admin when it is
//! shared, changes, shares, unshares or deletes it. What to save comes in
//! the query, under the names and rules of the Folders page's own address.

use laravel::auth::Authenticated;
use laravel::inertia;
use laravel::prelude::*;
use laravel::str::Ulid;

use crate::abilities::{self, Ability};
use crate::document_list::Asked;
use crate::models::User;
use crate::saved_filters;

#[laravel::input]
#[validate(authenticated)]
pub struct NewFilter {
    #[validate(required, max_length(100))]
    name: String,
}

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Query(asked): Query<Asked>,
    Valid(form): Valid<NewFilter>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    saved_filters::save(access.company, user.id, &form.name, asked).await?;
    inertia::flash("status", "Filter saved. Only you can see it.")?;
    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
pub struct FilterChange {
    #[validate(required, max_length(100))]
    name: String,
    /// Whether it looks for what the query asks from now on; without it only
    /// the name changes.
    #[serde(default)]
    replace: bool,
}

pub async fn update(
    user: Authenticated<User>,
    session: Session,
    Params(filter): Params<Ulid>,
    Query(asked): Query<Asked>,
    Valid(form): Valid<FilterChange>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let by = (user.id, access.abilities);
    let asked = form.replace.then_some(asked);
    saved_filters::change(access.company, by, filter, &form.name, asked).await?;
    inertia::flash("status", "Filter changed.")?;
    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
pub struct Sharing {
    #[validate(required, one_of("yes", "no"))]
    shared: String,
}

pub async fn share(
    user: Authenticated<User>,
    session: Session,
    Params(filter): Params<Ulid>,
    Valid(form): Valid<Sharing>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let by = (user.id, access.abilities);
    let shared = form.shared == "yes";
    saved_filters::set_shared(access.company, by, filter, shared).await?;
    inertia::flash(
        "status",
        if shared {
            "Filter shared with everyone in the company."
        } else {
            "Filter no longer shared."
        },
    )?;
    Ok(Redirect::back())
}

pub async fn destroy(
    user: Authenticated<User>,
    session: Session,
    Params(filter): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let by = (user.id, access.abilities);
    saved_filters::delete(access.company, by, filter).await?;
    inertia::flash("status", "Filter deleted.")?;
    Ok(Redirect::back())
}
