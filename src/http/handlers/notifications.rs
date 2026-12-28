//! The Notifications page (W10.5, D-228): what others did with the Documents
//! the person took part in, and when they have it by email.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::abilities::{self, Ability};
use crate::details;
use crate::models::User;
use crate::notifications::{self, Emails};

#[laravel::input]
#[validate(authenticated)]
pub struct Choice {
    #[validate(required)]
    emails: Emails,
}

/// What it shows is read from then on.
pub async fn show(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let (items, emails) = notifications::read(access.company, user.id).await?;
    Ok(inertia::render(
        "notifications/Index",
        props! { items, emails, today => details::today()? },
    ))
}

/// Have the emails at once, once a day or never.
pub async fn update(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<Choice>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    notifications::send_when(access.company, user.id, form.emails).await?;

    inertia::flash("status", "Saved.")?;
    Ok(Redirect::to("/notifications"))
}
