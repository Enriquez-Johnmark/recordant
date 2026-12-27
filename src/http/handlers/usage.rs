//! The Usage page (W7.2, D-207), for a company's admins (403 for anyone
//! else).

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::abilities::{self, Ability};
use crate::models::User;
use crate::usage;

pub async fn show(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let usage = usage::of(access.company).await?;
    Ok(inertia::render("usage/Index", props! { usage }))
}
