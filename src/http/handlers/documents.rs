//! Documents (W2.7): moving a filed Document to another Folder. It needs
//! Manage where the Document is and Contribute where it goes (D-151), and
//! changes who can open it at once. The Document page comes with W2.13.

use laravel::auth::Authenticated;
use laravel::inertia;
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::invalid;

use crate::abilities::{self, Ability};
use crate::folders;
use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct Destination {
    #[validate(required, max_length(26))]
    folder: String,
}

pub async fn move_to(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Valid(form): Valid<Destination>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let Ok(folder) = form.folder.trim().parse::<Ulid>() else {
        invalid!(folder => folders::CANNOT_FILE_THERE);
    };
    folders::move_document(access.company, user.id, document, folder).await?;
    inertia::flash("status", "Document moved.")?;
    Ok(Redirect::to(format!("/folders?folder={folder}")))
}
