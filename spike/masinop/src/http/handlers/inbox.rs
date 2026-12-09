use laravel::auth::Authenticated;
use laravel::inertia::{self, Page};

use crate::models::User;

#[laravel::auth::page(home)]
pub async fn show(_user: Authenticated<User>) -> Page {
    inertia::render("Inbox", ())
}
