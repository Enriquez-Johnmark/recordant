//! How to scan paper (W3.9, D-195): one page for everyone who uses the app.
//! It is the same for every company and reads nothing of any.

use laravel::auth::Authenticated;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::abilities::{self, Ability};
use crate::models::User;
use crate::splitting::SEPARATOR_SHEET;

pub async fn show(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    abilities::require(&session, user.id, Ability::Use).await?;
    Ok(inertia::render("scanning/Show", props! {}))
}

/// The sheet to put between two papers that are scanned together (W14.4,
/// D-249), to print.
pub async fn separator_sheet(
    user: Authenticated<User>,
    session: Session,
) -> laravel::Result<Download> {
    abilities::require(&session, user.id, Ability::Use).await?;
    Ok(Download::new("separator-sheet.pdf", SEPARATOR_SHEET)
        .with_header("content-type", "application/pdf"))
}
