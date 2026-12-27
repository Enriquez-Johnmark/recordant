//! How to scan paper (W3.9, D-195): one page for everyone who uses the app.
//! It is the same for every company and reads nothing of any.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::abilities::{self, Ability};
use crate::models::User;

pub async fn show(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    abilities::require(&session, user.id, Ability::Use).await?;
    Ok(inertia::render("scanning/Show", props! {}))
}
