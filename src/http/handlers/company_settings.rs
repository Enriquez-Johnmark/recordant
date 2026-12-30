//! The Company settings page (W7.1, D-165): how long people may be idle,
//! and the company's name and TIN, which our staff change. Admins only (403
//! for anyone else); a change needs a password re-entry (W1.9).

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::abilities::{self, Ability};
use crate::models::User;
use crate::sharing::{self, By};
use crate::{company_settings, reentry, single_sign_on, upload_links};

#[laravel::input]
#[validate(authenticated)]
pub struct IdleTime {
    #[validate(required)]
    idle_minutes: i16,
}

#[laravel::input]
#[validate(authenticated)]
pub struct Fingerprints {
    on: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SigningIn {
    required: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct Sharing {
    by: By,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UploadLinks {
    on: bool,
}

pub async fn show(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let settings = company_settings::of(access.company).await?;
    Ok(inertia::render(
        "company-settings/Index",
        props! {
            settings => settings,
            idle_choices => company_settings::IDLE_CHOICES,
            // What requiring it would ask of everyone: what this admin just
            // signed in with themselves (W15.8).
            signed_in_with => single_sign_on::of(&session),
            // Whether the sign-in page has such a button at all.
            sign_in_accounts => !single_sign_on::Provider::offered().is_empty(),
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

/// Send the admins the Activity log's fingerprint every week, or no longer
/// (W11.6, D-226).
pub async fn update_fingerprints(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<Fingerprints>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    company_settings::send_fingerprints(&reentered, access.company, user.id, form.on).await?;

    inertia::flash("status", "Saved.")?;
    Ok(Redirect::to("/company-settings"))
}

/// Who may share Documents with people outside the company (W12.1, D-248).
pub async fn update_sharing(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<Sharing>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    sharing::set(&reentered, access.company, user.id, form.by).await?;

    let said = match form.by {
        By::Nobody => "Saved. No share link opens anything any more.",
        By::Manage | By::Contribute => "Saved. It holds from now on.",
    };
    inertia::flash("status", said)?;
    Ok(Redirect::to("/company-settings"))
}

/// Whether people may make links through which someone outside sends files
/// (W12.3, D-254).
pub async fn update_upload_links(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<UploadLinks>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    upload_links::set(&reentered, access.company, user.id, form.on).await?;

    let said = if form.on {
        "Saved. People can make upload links from their Inbox."
    } else {
        "Saved. No upload link takes a file any more."
    };
    inertia::flash("status", said)?;
    Ok(Redirect::to("/company-settings"))
}

/// Require what this admin signed in with of everyone, or take that back
/// (W15.8, D-221).
pub async fn update_sign_in(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<SigningIn>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    let with = single_sign_on::of(&session);
    single_sign_on::require(&reentered, access.company, user.id, with, form.required).await?;

    inertia::flash("status", "Saved. It holds from everyone's next click.")?;
    Ok(Redirect::to("/company-settings"))
}
