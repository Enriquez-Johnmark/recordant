//! The AI help page (W14.1, D-259), one of the company's settings: what is
//! sent and to whom, whether it is on, and what it used. For admins (403 for
//! anyone else), and a 404 where there is no AI.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::abilities::{self, Ability};
use crate::models::User;
use crate::{ai, reentry};

#[laravel::input]
#[validate(authenticated)]
pub struct Switch {
    on: bool,
}

pub async fn show(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let overview = ai::overview(access.company).await?;
    Ok(inertia::render("ai-help/Index", props! { overview }))
}

pub async fn switch(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<Switch>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    ai::set(&reentered, access.company, user.id, form.on).await?;

    let said = if form.on {
        "AI help is on."
    } else {
        "AI help is off. Nothing is sent any more."
    };
    inertia::flash("status", said)?;
    Ok(Redirect::to("/ai-help"))
}
