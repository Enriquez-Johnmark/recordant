//! Commenting on a Document and deleting a comment (W10.6, D-230), each
//! returning to the Document's page. `src/comments.rs` decides who may.

use laravel::auth::Authenticated;
use laravel::inertia;
use laravel::prelude::*;
use laravel::str::Ulid;

use crate::abilities::{self, Ability};
use crate::comments::{self, Said};
use crate::models::User;

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Valid(said): Valid<Said>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let not_told = comments::add(access.company, user.id, document, &said).await?;
    inertia::flash("commented", added(&not_told))?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

/// What the writer is told beside the comments, with those a mention does not reach.
fn added(not_told: &[String]) -> String {
    let names = match not_told {
        [] => return "Comment added.".to_owned(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    };
    format!("Comment added. {names} can’t read the comments on this Document, so nothing was sent.")
}

pub async fn destroy(
    user: Authenticated<User>,
    session: Session,
    Params((document, comment)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    comments::delete(access.company, user.id, document, comment).await?;
    inertia::flash("commented", "Comment deleted.")?;
    Ok(Redirect::to(format!("/documents/{document}")))
}
