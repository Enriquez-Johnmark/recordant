//! Documents. Moving a filed Document to another Folder (W2.7) needs Manage
//! where the Document is and Contribute where it goes (D-151), and changes
//! who can open it at once. Changing its details or type (W2.5) needs
//! Contribute on its Folder (D-156). The Document page comes with W2.13.

use laravel::auth::Authenticated;
use laravel::inertia;
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::invalid;

use crate::abilities::{self, Ability};
use crate::details::{self, Changes};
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

/// Change a filed Document's title, details or type (W2.5, D-156).
pub async fn update_details(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Valid(form): Valid<Changes>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let folder = details::change(access.company, user.id, document, &form).await?;
    inertia::flash("status", "Details saved.")?;
    Ok(Redirect::to(format!("/folders?folder={folder}")))
}
