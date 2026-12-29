//! The page of Documents past their retention (W11.1, D-236), beside Trash,
//! and keeping one longer, from there or from its own page. For a company's
//! admins; `src/retention.rs` decides.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;

use crate::abilities::{self, Ability};
use crate::models::User;
use crate::retention::{self, Asked, Longer};

pub async fn show(
    user: Authenticated<User>,
    session: Session,
    Query(asked): Query<Asked>,
) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let shown = retention::page(access.company, user.id, asked).await?;
    Ok(inertia::render("retention/Index", props! { shown }))
}

pub async fn keep_longer(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Valid(typed): Valid<Longer>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    retention::keep_longer(access.company, user.id, document, &typed).await?;
    inertia::flash("status", "Kept longer.")?;
    Ok(Redirect::back())
}

pub async fn keep_as_usual(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    retention::keep_as_usual(access.company, user.id, document).await?;
    inertia::flash("status", "Kept no longer than its type says.")?;
    Ok(Redirect::back())
}
