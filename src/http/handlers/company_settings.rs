//! The Company settings page (W7.1, D-165): how long people may be idle,
//! and the company's name and TIN, which our staff change. Admins only (403
//! for anyone else); a change needs a password re-entry (W1.9).

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::abilities::{self, Ability};
use crate::models::User;
use crate::{company_settings, reentry};

#[laravel::input]
#[validate(authenticated)]
pub struct IdleTime {
    #[validate(required)]
    idle_minutes: i16,
}

pub async fn show(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let settings = company_settings::of(access.company).await?;
    Ok(inertia::render(
        "company-settings/Index",
        props! {
            settings => settings,
            idle_choices => company_settings::IDLE_CHOICES,
            reading => company_settings::reading(access.company).await?,
        },
    ))
}

pub async fn update(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<IdleTime>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    company_settings::set_idle_minutes(&reentered, access.company, user.id, form.idle_minutes)
        .await?;

    inertia::flash("status", "Saved. It counts from everyone's next click.")?;
    Ok(Redirect::to("/company-settings"))
}
