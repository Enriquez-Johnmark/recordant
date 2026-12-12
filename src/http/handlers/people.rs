//! The People page (W1.4, D-145): a company admin sees the members and the
//! open invitations, invites someone into one of the company's roles, and
//! re-sends or cancels an invitation. Changing roles and deactivating come
//! with W7.1. Admins only (403 for anyone else); another company's
//! invitation is not found (404).
//!
//! Sending and re-sending need a password re-entry (W1.9); cancelling does
//! not, because it only takes access away from someone who has none yet.

use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use serde::Serialize;

use crate::abilities::{self, Ability};
use crate::models::User;
use crate::{invitations, mfa, reentry, tenancy};

#[derive(Serialize, db::FromRow)]
pub struct Member {
    id: i64,
    name: String,
    email: String,
    role: String,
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

pub async fn show(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let company = access.company;
    let now = i64::try_from(mfa::now()).unwrap_or(i64::MAX);

    let (members, open, roles) = tenancy::within(company, async |tx| {
        let members = db::query!(
            tx,
            "SELECT u.id, u.name, u.email, r.name AS role
             FROM memberships m
             JOIN users u ON u.id = m.user_id
             JOIN roles r ON r.company_id = m.company_id AND r.id = m.role_id
             ORDER BY lower(u.name), u.id"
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
        let roles = db::query!(tx, "SELECT id, name FROM roles ORDER BY lower(name), id")
            .select_as::<RoleChoice>()
            .await?;
        Ok((members, open, roles))
    })
    .await?;

    Ok(inertia::render(
        "people/Index",
        props! {
            members => members,
            invitations => open,
            roles => roles,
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
