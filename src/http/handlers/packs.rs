//! Industry packs in a company's settings (W13.1, D-238): what each adds, for
//! the admin who switches it on, takes what a newer version has, or switches
//! it off. No password re-entry: a pack changes nobody's access.
//! `src/packs.rs` decides.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;

use crate::abilities::{self, Ability};
use crate::models::User;
use crate::packs::{self, Chosen};

const PAGE: &str = "/packs";

/// The company `user` runs.
async fn company(session: &Session, user: i64) -> laravel::Result<Ulid> {
    Ok(abilities::require(session, user, Ability::Admin)
        .await?
        .company)
}

pub async fn index(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let company = company(&session, user.id).await?;
    let packs = packs::all(company).await?;
    Ok(inertia::render("packs/Index", props! { packs }))
}

pub async fn show(
    user: Authenticated<User>,
    session: Session,
    Params(pack): Params<Ulid>,
) -> laravel::Result<Page> {
    let company = company(&session, user.id).await?;
    let pack = packs::offer(company, user.id, pack).await?;
    Ok(inertia::render("packs/Show", props! { pack }))
}

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Params(pack): Params<Ulid>,
    Valid(chosen): Valid<Chosen>,
) -> laravel::Result<Redirect> {
    let company = company(&session, user.id).await?;
    let taken = packs::take(company, user.id, pack, &chosen).await?;
    let status = if taken.switched_on {
        format!(
            "“{}” is switched on. What it added is yours to change.",
            taken.name
        )
    } else {
        "Saved. What you had is as it was.".to_owned()
    };
    inertia::flash("status", status)?;
    Ok(Redirect::to(format!("{PAGE}/{pack}")))
}

pub async fn destroy(
    user: Authenticated<User>,
    session: Session,
    Params(pack): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let company = company(&session, user.id).await?;
    let done = packs::switch_off(company, user.id, pack).await?;
    let deleted = match done.deleted {
        0 => "No Document type was deleted.".to_owned(),
        1 => "1 Document type was deleted.".to_owned(),
        many => format!("{many} Document types were deleted."),
    };
    let stayed = match done.stayed {
        0 => String::new(),
        1 => " 1 is in use and stays.".to_owned(),
        many => format!(" {many} are in use and stay."),
    };
    inertia::flash(
        "status",
        format!("“{}” is switched off. {deleted}{stayed}", done.name),
    )?;
    Ok(Redirect::to(PAGE))
}
