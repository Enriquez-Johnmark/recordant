//! The line items found in a Version (W14.5, D-218): confirming or refusing
//! them, and the confirmed ones as a CSV file. The page of the Document shows
//! them (`documents.rs`).

use laravel::auth::Authenticated;
use laravel::http::{Download, Request};
use laravel::inertia;
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::invalid;

use crate::abilities::{self, Ability};
use crate::activity::Origin;
use crate::findings::{self, Answer};
use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct Answered {
    /// `confirmed` or `refused`.
    #[validate(required, max_length(9))]
    answer: String,
    /// Which lines they saw.
    found_in: i64,
}

pub async fn answer(
    user: Authenticated<User>,
    session: Session,
    Params((document, number)): Params<(Ulid, i32)>,
    Valid(form): Valid<Answered>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let Some(answer) = Answer::named(&form.answer) else {
        invalid!(answer => "Confirm these lines or refuse them.");
    };
    let version = (document, number);
    findings::answer(access.company, user.id, version, form.found_in, answer).await?;
    inertia::flash(
        "status",
        match answer {
            Answer::Confirmed => "Line items confirmed.",
            Answer::Refused => "Line items refused.",
        },
    )?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

pub async fn download(
    user: Authenticated<User>,
    session: Session,
    Params((document, number)): Params<(Ulid, i32)>,
    request: Request,
) -> laravel::Result<Download> {
    let access = abilities::require(&session, user.id, Ability::Download).await?;
    let origin = Origin::of(&request);
    let version = (document, number);
    let (name, file, _logged) = findings::file(access.company, user.id, version, &origin).await?;
    Ok(Download::new(name, file))
}
