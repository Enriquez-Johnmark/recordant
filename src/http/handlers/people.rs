//! The People page (W1.4, D-145): a company admin sees the members and the
//! open invitations, invites someone into one of the company's roles, and
//! re-sends or cancels an invitation. Since W7.1 (D-165) an admin also gives
//! a member another role, deactivates and reactivates them, and resets their
//! two-step sign-in. Admins only (403 for anyone else); another company's
//! invitation or member is not found (404).
//!
//! Everything but cancelling an invitation needs a password re-entry (W1.9):
//! that only takes access away from someone who has none yet.

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use serde::Serialize;

use crate::abilities::{self, Ability};
use crate::models::User;
use crate::{factors, invitations, members, mfa, reentry, roles, tenancy};

#[derive(Serialize, db::FromRow)]
pub struct Member {
    id: i64,
    name: String,
    email: String,
    role: String,
    role_id: Ulid,
    /// When an admin ended their access; none while they work here.
    deactivated_at: Option<String>,
}

#[derive(Serialize, db::FromRow)]
pub struct OpenInvitation {
    id: Ulid,
    name: String,
    email: String,
    role: String,
    sent_at: String,
    expires_at: String,
    expired: bool,
}

#[derive(Serialize, db::FromRow)]
pub struct RoleChoice {
    id: Ulid,
    name: String,
    /// `admin`, `staff` or `viewer` for a preset, whatever its name is now.
    preset: Option<String>,
    /// It runs the company.
    admin: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewInvitation {
    #[validate(required, max_length(255))]
    name: String,
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    email: String,
    #[validate(required)]
    role: Ulid,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RoleGiven {
    #[validate(required)]
    role: Ulid,
}

#[laravel::input]
#[validate(authenticated)]
pub struct Deactivated {
    deactivated: bool,
}

pub async fn show(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let company = access.company;
    let now = i64::try_from(mfa::now()).unwrap_or(i64::MAX);

    let (members, open, roles, only_managers) = tenancy::within(company, async |tx| {
        let members = db::query!(
            tx,
            "SELECT u.id, u.name, u.email, r.name AS role, m.role_id,
                    to_char(m.deactivated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS deactivated_at
             FROM memberships m
             JOIN users u ON u.id = m.user_id
             JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
             ORDER BY m.deactivated_at IS NOT NULL, lower(u.name), u.id"
        )
        .select_as::<Member>()
        .await?;
        let open = db::query!(
            tx,
            "SELECT i.id, i.name, i.email, r.name AS role,
                    to_char(i.sent_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS sent_at,
                    to_char(i.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS expires_at,
                    i.expires_at <= to_timestamp({now}) AS expired
             FROM invitations i
             JOIN roles r ON r.company_id = i.company_id AND r.id = i.role_id
             WHERE i.accepted_at IS NULL AND i.cancelled_at IS NULL
             ORDER BY i.sent_at DESC, i.id"
        )
        .select_as::<OpenInvitation>()
        .await?;
        let roles = db::query!(
            tx,
            "SELECT id, name, preset, 'admin' = ANY (abilities) AS admin FROM roles ORDER BY lower(name), id"
        )
        .select_as::<RoleChoice>()
        .await?;
        let only_managers = members::only_managers(tx).await?;
        Ok((members, open, roles, only_managers))
    })
    .await?;

    Ok(inertia::render(
        "people/Index",
        props! {
            members => members,
            invitations => open,
            roles => roles,
            me => user.id,
            only_managers => only_managers,
            open_limit => invitations::OPEN_LIMIT,
            days => invitations::DAYS,
        },
    ))
}

pub async fn invite(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<NewInvitation>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    let name = form.name.trim();
    let email = form.email.trim();
    invitations::send(&reentered, access.company, &user, email, name, form.role).await?;

    // The same words whether or not the address has an account (D-145).
    inertia::flash("status", format!("Invitation sent to {email}."))?;
    Ok(Redirect::to("/people"))
}

pub async fn resend(
    user: Authenticated<User>,
    session: Session,
    Params(invitation): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    invitations::resend(&reentered, access.company, &user, invitation).await?;

    inertia::flash(
        "status",
        "Invitation sent again. The earlier link no longer works.",
    )?;
    Ok(Redirect::to("/people"))
}

pub async fn cancel(
    user: Authenticated<User>,
    session: Session,
    Params(invitation): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    invitations::cancel(access.company, user.id, invitation).await?;

    inertia::flash("status", "Invitation cancelled. Its link no longer works.")?;
    Ok(Redirect::to("/people"))
}

/// Give a member another role (W7.1, D-165).
pub async fn change_role(
    user: Authenticated<User>,
    session: Session,
    Params(member): Params<i64>,
    Valid(form): Valid<RoleGiven>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    roles::change_member_role(&reentered, access.company, user.id, member, form.role).await?;

    inertia::flash(
        "status",
        "Role changed. From their next click, the new role decides what they can open and do, and no longer the old one.",
    )?;
    Ok(Redirect::to("/people"))
}

/// End a member's access, or give it back (W7.1, D-165).
pub async fn set_deactivated(
    user: Authenticated<User>,
    session: Session,
    Params(member): Params<i64>,
    Valid(form): Valid<Deactivated>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    if form.deactivated {
        members::deactivate(&reentered, access.company, user.id, member).await?;
        inertia::flash("status", "Deactivated. They can no longer work here.")?;
    } else {
        members::reactivate(&reentered, access.company, user.id, member).await?;
        inertia::flash("status", "Reactivated. They can sign in again.")?;
    }
    Ok(Redirect::to("/people"))
}

/// Reset a member's two-step sign-in (W1.6, D-144).
pub async fn reset_two_step(
    user: Authenticated<User>,
    session: Session,
    Params(member): Params<i64>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    factors::reset_member(&reentered, access.company, user.id, member).await?;

    inertia::flash(
        "status",
        "Two-step sign-in reset. They set it up again when they next sign in, and we emailed them.",
    )?;
    Ok(Redirect::to("/people"))
}
