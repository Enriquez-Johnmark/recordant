//! The pack builder in our staff console (W13.1, D-238). Publishing asks for
//! the password when it was not typed in the last 10 minutes (W1.9).
//! `src/packs/builder.rs` decides.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;

use crate::models::User;
use crate::packs::builder::{self, NewPack, Typed, Written};
use crate::reentry;

const PAGE: &str = "/console/packs";

pub async fn index(_staff: Authenticated<User>) -> laravel::Result<Page> {
    let packs = builder::all().await?;
    let written = Written::offered()?;
    Ok(inertia::render("console/Packs", props! { packs, written }))
}

pub async fn store(
    staff: Authenticated<User>,
    Valid(form): Valid<NewPack>,
) -> laravel::Result<Redirect> {
    let pack = builder::start(staff.id, &form).await?;
    inertia::flash(
        "status",
        "Pack started. No company sees it before it is published.",
    )?;
    Ok(Redirect::to(format!("{PAGE}/{pack}")))
}

pub async fn show(
    _staff: Authenticated<User>,
    Params(pack): Params<Ulid>,
) -> laravel::Result<Page> {
    let pack = builder::show(pack).await?;
    Ok(inertia::render("console/Pack", props! { pack }))
}

pub async fn update(
    _staff: Authenticated<User>,
    Params(pack): Params<Ulid>,
    Valid(form): Valid<Typed>,
) -> laravel::Result<Redirect> {
    builder::save(pack, &form).await?;
    inertia::flash(
        "status",
        "Draft saved. Companies see it once it is published.",
    )?;
    Ok(Redirect::to(format!("{PAGE}/{pack}")))
}

#[laravel::input]
#[validate(authenticated)]
pub struct Publishing {
    /// How often the draft was saved when it was read.
    edits: i32,
}

pub async fn publish(
    staff: Authenticated<User>,
    session: Session,
    Params(pack): Params<Ulid>,
    Valid(form): Valid<Publishing>,
) -> laravel::Result<Redirect> {
    let reentered = reentry::require(&session)?;
    let number = builder::publish(&reentered, staff.id, pack, form.edits).await?;
    inertia::flash("status", format!("Version {number} is published."))?;
    Ok(Redirect::to(format!("{PAGE}/{pack}")))
}

pub async fn withdraw(
    staff: Authenticated<User>,
    Params(pack): Params<Ulid>,
) -> laravel::Result<Redirect> {
    builder::withdraw(staff.id, pack, true).await?;
    inertia::flash(
        "status",
        "The pack is no longer offered. Companies keep what they took.",
    )?;
    Ok(Redirect::to(format!("{PAGE}/{pack}")))
}

pub async fn offer(
    staff: Authenticated<User>,
    Params(pack): Params<Ulid>,
) -> laravel::Result<Redirect> {
    builder::withdraw(staff.id, pack, false).await?;
    inertia::flash("status", "The pack is offered again.")?;
    Ok(Redirect::to(format!("{PAGE}/{pack}")))
}

pub async fn destroy(
    _staff: Authenticated<User>,
    Params(pack): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let name = builder::delete(pack).await?;
    inertia::flash("status", format!("“{name}” is deleted."))?;
    Ok(Redirect::to(PAGE))
}
