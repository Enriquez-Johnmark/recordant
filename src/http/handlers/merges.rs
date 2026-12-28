//! Merging duplicate Contacts and Projects, and undoing it (W14.13, D-225):
//! for company admins, from the page of the one that is kept. The page of one
//! that was merged is that one's too.

use laravel::auth::Authenticated;
use laravel::inertia;
use laravel::prelude::*;
use laravel::str::Ulid;

use crate::abilities::{self, Ability};
use crate::links::To;
use crate::merges;
use crate::models::User;
use crate::tenancy;

const fn pages(to: To) -> &'static str {
    match to {
        To::Contact => "contacts",
        To::Project => "projects",
    }
}

/// The page of the one that `record` was merged into, when it was: an older
/// address, or a bookmark, leads there. `rest` is what follows the id.
pub(super) async fn moved(
    company: Ulid,
    record: (To, Ulid),
    rest: &str,
) -> laravel::Result<Option<Response>> {
    let kept = tenancy::within(company, async |tx| merges::kept_for(tx, record).await).await?;
    Ok(kept.map(|kept| Redirect::to(format!("/{}/{kept}{rest}", pages(record.0))).into_response()))
}

#[laravel::input]
#[validate(authenticated)]
pub struct Duplicate {
    /// The id of the one that leaves the list, or what was typed when it is
    /// none.
    #[serde(default)]
    #[validate(max_length(200))]
    duplicate: Option<String>,
}

async fn merge(
    session: &Session,
    user: i64,
    (to, kept): (To, Ulid),
    duplicate: &Duplicate,
) -> laravel::Result<Redirect> {
    let access = abilities::require(session, user, Ability::Admin).await?;
    let typed = duplicate.duplicate.as_deref();
    let name = merges::merge(access.company, user, (to, kept), typed).await?;
    inertia::flash("status", format!("“{name}” merged into this one."))?;
    Ok(Redirect::to(format!("/{}/{kept}", pages(to))))
}

async fn undo(
    session: &Session,
    user: i64,
    (to, kept): (To, Ulid),
    merged: Ulid,
) -> laravel::Result<Redirect> {
    let access = abilities::require(session, user, Ability::Admin).await?;
    let name = merges::undo(access.company, user, (to, kept), merged).await?;
    inertia::flash("status", format!("“{name}” is on its own again."))?;
    Ok(Redirect::to(format!("/{}/{kept}", pages(to))))
}

pub async fn merge_contact(
    user: Authenticated<User>,
    session: Session,
    Params(kept): Params<Ulid>,
    Valid(duplicate): Valid<Duplicate>,
) -> laravel::Result<Redirect> {
    merge(&session, user.id, (To::Contact, kept), &duplicate).await
}

pub async fn merge_project(
    user: Authenticated<User>,
    session: Session,
    Params(kept): Params<Ulid>,
    Valid(duplicate): Valid<Duplicate>,
) -> laravel::Result<Redirect> {
    merge(&session, user.id, (To::Project, kept), &duplicate).await
}

pub async fn undo_contact(
    user: Authenticated<User>,
    session: Session,
    Params((kept, merged)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Redirect> {
    undo(&session, user.id, (To::Contact, kept), merged).await
}

pub async fn undo_project(
    user: Authenticated<User>,
    session: Session,
    Params((kept, merged)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Redirect> {
    undo(&session, user.id, (To::Project, kept), merged).await
}
