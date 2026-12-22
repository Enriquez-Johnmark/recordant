//! Version states (W2.2, D-150): marking a Version Official, which also
//! restores a Superseded or Withdrawn one, and withdrawing the Official with
//! a reason. Both need Manage on the Document's Folder. A Version's revision
//! label and issue status (W2.6, D-157) need Contribute for a Draft and
//! Manage for any other. Each is done on the Document page and returns to it
//! (W2.13, D-158).

use laravel::auth::Authenticated;
use laravel::inertia;
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::{Sometimes, invalid};

use crate::abilities::{self, Ability};
use crate::models::User;
use crate::versions;

/// What a withdrawal without a reason is told.
pub const REASON_NEEDED: &str = "Say why this Version is withdrawn.";

#[laravel::input]
#[validate(authenticated)]
pub struct Marking {
    #[serde(default)]
    #[validate(max_length(1000))]
    note: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct Withdrawal {
    #[serde(default)]
    #[validate(max_length(1000))]
    reason: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    note: Option<String>,
}

pub async fn mark_official(
    user: Authenticated<User>,
    session: Session,
    Params(version): Params<Ulid>,
    Valid(form): Valid<Marking>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let note = form.note.as_deref();
    let document = versions::mark_official(access.company, user.id, version, note).await?;
    inertia::flash("status", "Version marked Official.")?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

pub async fn withdraw(
    user: Authenticated<User>,
    session: Session,
    Params(version): Params<Ulid>,
    Valid(form): Valid<Withdrawal>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    // The default middleware trims what was typed and makes a blank none.
    let Some(reason) = form.reason.as_deref() else {
        invalid!(reason => REASON_NEEDED);
    };
    let note = form.note.as_deref();
    let document = versions::withdraw(access.company, user.id, version, reason, note).await?;
    inertia::flash("status", "Version withdrawn.")?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

/// A label the form leaves out stays; one it sends blank is cleared.
#[laravel::input]
#[validate(authenticated)]
pub struct Labelling {
    #[validate(max_length(50))]
    revision_label: Sometimes<Option<String>>,
    #[validate(max_length(100))]
    issue_status: Sometimes<Option<String>>,
}

pub async fn label(
    user: Authenticated<User>,
    session: Session,
    Params(version): Params<Ulid>,
    Valid(form): Valid<Labelling>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let labels = versions::SentLabels {
        revision_label: form.revision_label.present().map(Option::as_deref),
        issue_status: form.issue_status.present().map(Option::as_deref),
    };
    let document = versions::label(access.company, user.id, version, labels).await?;
    inertia::flash("status", "Version labels saved.")?;
    Ok(Redirect::to(format!("/documents/{document}")))
}
