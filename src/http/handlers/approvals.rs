//! Approving a Version (W10.1, D-233): asking for it, stopping that, and
//! saying yes or no when it is one's turn. All of it is done on the Document
//! page and returns to it. `src/approvals.rs` decides who may.

use laravel::auth::Authenticated;
use laravel::inertia;
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::invalid;

use crate::abilities::{self, Ability};
use crate::approvals::{self, Answer};
use crate::models::User;

/// What a rejection without a reason is told.
pub const REASON_NEEDED: &str = "Say why you don’t approve this Version.";

pub async fn ask(
    user: Authenticated<User>,
    session: Session,
    Params(version): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let document = approvals::ask(access.company, user.id, version).await?;
    back("Approval asked for.", document)
}

pub async fn cancel(
    user: Authenticated<User>,
    session: Session,
    Params(version): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let document = approvals::cancel(access.company, user.id, version).await?;
    back("This Version doesn’t wait for approval any more.", document)
}

pub async fn approve(
    user: Authenticated<User>,
    session: Session,
    Params(version): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let document = approvals::answer(access.company, user.id, version, Answer::Approve).await?;
    back("Version approved.", document)
}

#[laravel::input]
#[validate(authenticated)]
pub struct Rejection {
    #[serde(default)]
    #[validate(max_length(1000))]
    reason: Option<String>,
}

pub async fn reject(
    user: Authenticated<User>,
    session: Session,
    Params(version): Params<Ulid>,
    Valid(form): Valid<Rejection>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    // The default middleware trims what was typed and makes a blank none.
    let Some(reason) = form.reason.as_deref() else {
        invalid!(reason => REASON_NEEDED);
    };
    let answer = Answer::Reject(reason);
    let document = approvals::answer(access.company, user.id, version, answer).await?;
    back("Version rejected.", document)
}

fn back(said: &str, document: Ulid) -> laravel::Result<Redirect> {
    inertia::flash("status", said)?;
    Ok(Redirect::to(format!("/documents/{document}")))
}
