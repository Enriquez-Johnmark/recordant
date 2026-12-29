//! Invitations (W1.4, F1.2, D-145): how people join a company.
//!
//! - A company admin invites a person by name and email address into one of
//!   the company's roles, from the People page. Sending and re-sending need a
//!   password re-entry (W1.9); cancelling does not. Our staff invite a new
//!   company's first admin from the console (`console_*` functions in the
//!   database).
//! - The email carries a link with a random token; the database keeps its
//!   SHA-256 only. A link works once, for [`DAYS`] days. Re-sending makes a
//!   new link, ends the old one and starts the days again.
//! - One open invitation per address per company, at most [`OPEN_LIMIT`]
//!   open per company, and at most [`SENDS_PER_HOUR`] sends an hour per
//!   person who sends them.
//! - A new person sets a password and is a member at once, with their
//!   address verified; they then set up two-step sign-in. Someone with an
//!   account signs in and joins. The admin is told "Invitation sent" either
//!   way, so sending never reveals who has an account. A staff account never
//!   joins a company (D-139).
//! - The company's log records sent, re-sent, accepted and cancelled.
//! - Someone who joins into a role that opens a Confidential folder is told
//!   to those who manage it (W7.1, D-165, `src/confidential.rs`).
//!
//! Every query on an invitation runs inside the company guard; a link's
//! token names its company through `invitation_company`, a lookup owned by
//! `recordant_lookup` (database/sql/0012_invitations.sql).

use std::collections::HashSet;

use laravel::db::{self, Transaction};
use laravel::hash::{self, Password};
use laravel::mail::{self, Mailable, Message};
use laravel::rate_limit::{self, Limit};
use laravel::str::{self, Ulid};
use laravel::validation::invalid;
use laravel::view::{data, view};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::abilities::{self, Ability};
use crate::activity::{self, By, Event};
use crate::confidential::{self, Cause, Notices};
use crate::models::User;
use crate::reentry::Reentered;
use crate::{mfa, portal, tenancy};

/// How long a link works.
pub const DAYS: u64 = 7;
/// Open invitations a company may have at once.
pub const OPEN_LIMIT: i64 = 50;
/// Invitations one person may send (or re-send) in an hour.
pub const SENDS_PER_HOUR: u32 = 20;

pub const ALREADY_MEMBER: &str = "This person is already a member of the company.";
pub const DEACTIVATED_MEMBER: &str =
    "This person is deactivated. Reactivate them in the list below instead.";
pub const ALREADY_INVITED: &str =
    "This address already has an invitation. Re-send or cancel it in the list below.";
pub const TOO_MANY_OPEN: &str =
    "The company has 50 invitations waiting. Cancel some before sending more.";
pub const TOO_MANY_SENDS: &str = "You've sent 20 invitations in the last hour. Try again later.";
pub const NO_SUCH_ROLE: &str = "Choose one of the company's roles.";
/// A link that was used, cancelled, re-sent or has expired, or never was.
pub const GONE: &str =
    "This invitation link no longer works. Ask the person who invited you to send a new one.";

/// The name shown as the sender of our staff's invitations.
const RECORDANT: &str = "Recordant";

/// A new link: the token for the email, and its stored form.
pub(crate) struct Token {
    pub(crate) plain: String,
    pub(crate) hash: String,
}

impl Token {
    pub(crate) fn new() -> Self {
        let plain = str::random(40);
        let hash = hash(&plain);
        Self { plain, hash }
    }
}

/// A token's stored form: its SHA-256 in hexadecimal. The token is 40
/// random letters and digits, so no key or slow hash is needed.
#[must_use]
pub fn hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// The link in the email.
#[must_use]
pub fn link(token: &str) -> String {
    format!("{}/invitations/{token}", laravel::config().app.url)
}

/// Now and the expiry of a link sent now, in seconds, from the app's clock
/// so tests can travel in time.
pub(crate) fn sent_and_expiry() -> (i64, i64) {
    let now = i64::try_from(mfa::now()).unwrap_or(i64::MAX);
    let days = i64::try_from(DAYS * 24 * 60 * 60).unwrap_or(i64::MAX);
    (now, now.saturating_add(days))
}

pub(crate) fn now() -> i64 {
    i64::try_from(mfa::now()).unwrap_or(i64::MAX)
}

fn sends_key(sender: i64) -> String {
    format!("invitations-sent:{sender}")
}

/// Refuse when `sender` has sent their hour's invitations.
pub(crate) async fn check_sends(sender: i64) -> laravel::Result<()> {
    if rate_limit::check(&sends_key(sender), Limit::per_hour(SENDS_PER_HOUR))
        .await?
        .is_err()
    {
        invalid!(email => TOO_MANY_SENDS);
    }
    Ok(())
}

pub(crate) async fn count_send(sender: i64) -> laravel::Result<()> {
    rate_limit::hit(&sends_key(sender), Limit::per_hour(SENDS_PER_HOUR)).await?;
    Ok(())
}

/// The email (D-145): who invites, to which company and role, until when,
/// and the link. No tracking.
#[derive(Debug, Clone, Serialize)]
pub struct InvitationEmail {
    pub name: String,
    pub inviter: String,
    pub company: String,
    pub role: String,
    /// The expiry, as people in the Philippines read it.
    pub expires: String,
    pub url: String,
}

impl InvitationEmail {
    fn new(
        name: &str,
        inviter: &str,
        company: &str,
        role: &str,
        expires_at: i64,
        token: &str,
    ) -> Self {
        Self {
            name: name.to_owned(),
            inviter: inviter.to_owned(),
            company: company.to_owned(),
            role: role.to_owned(),
            expires: crate::mail::manila(expires_at),
            url: link(token),
        }
    }

    /// The subject: "Maria Santos invited you to Dela Cruz Trading on
    /// Recordant", or "Recordant invited you to Dela Cruz Trading" when our
    /// staff sent it.
    #[must_use]
    pub fn subject(&self) -> String {
        if self.inviter == RECORDANT {
            format!("{RECORDANT} invited you to {}", self.company)
        } else {
            format!(
                "{} invited you to {} on {RECORDANT}",
                self.inviter, self.company
            )
        }
    }
}

impl Mailable for InvitationEmail {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new()
            .subject(self.subject())
            .view(view("mail.invitation", data! { email => self })))
    }
}

async fn send_email(email: &str, invitation: InvitationEmail) -> laravel::Result<()> {
    mail::to((email, invitation.name.as_str()))
        .queue(invitation)
        .await?;
    Ok(())
}

/// The company's name, in an open company transaction.
pub(crate) async fn company_name(
    tx: &mut Transaction<'_>,
    company: Ulid,
) -> laravel::Result<String> {
    db::query!(tx, "SELECT name FROM companies WHERE id = {company}")
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::Error::msg("the company is gone"))
}

/// Invite `name` at `email` into `role` of `company`, as the company admin
/// `admin`. The address is lower-cased and trimmed by the caller.
///
/// # Errors
///
/// 403 when `admin` is not a company admin; a validation error naming the
/// field when the address is a member's or already invited, the role is
/// not the company's, or a limit is reached; or a query's error. Nothing is
/// written or sent on error.
pub async fn send(
    _reentered: &Reentered,
    company: Ulid,
    admin: &User,
    email: &str,
    name: &str,
    role: Ulid,
) -> laravel::Result<()> {
    check_sends(admin.id).await?;
    let token = Token::new();
    let (sent_at, expires_at) = sent_and_expiry();
    let admin_id = admin.id;

    let (company_name, role_name) = abilities::within_requiring(company, admin_id, Ability::Admin, async |tx| {
        // Held, so the role is not deleted before the invitation is saved.
        let Some(role_name) = db::query!(tx, "SELECT name FROM roles WHERE id = {role} FOR KEY SHARE")
            .scalar::<String>()
            .await?
        else {
            invalid!(role => NO_SUCH_ROLE);
        };
        // Inside the guard, users shows only this company's members.
        let active: Option<bool> = db::query!(
            tx,
            "SELECT m.deactivated_at IS NULL
             FROM users u JOIN memberships m ON m.user_id = u.id WHERE u.email = {email}"
        )
        .scalar()
        .await?;
        match active {
            Some(true) => invalid!(email => ALREADY_MEMBER),
            Some(false) => invalid!(email => DEACTIVATED_MEMBER),
            None => {}
        }
        let open: Option<i64> = db::query!(
            tx,
            "SELECT count(*) FROM invitations
             WHERE accepted_at IS NULL AND cancelled_at IS NULL AND expires_at > to_timestamp({sent_at})"
        )
        .scalar()
        .await?;
        if open.unwrap_or(0) >= OPEN_LIMIT {
            invalid!(email => TOO_MANY_OPEN);
        }

        let id = str::ulid();
        let added = db::query!(
            tx,
            "INSERT INTO invitations (company_id, id, email, name, role_id, token_hash, invited_by, sent_at, expires_at)
             VALUES ({company}, {id}, {email}, {name}, {role}, {token.hash}, {admin_id},
                     to_timestamp({sent_at}), to_timestamp({expires_at}))
             ON CONFLICT (company_id, email) WHERE accepted_at IS NULL AND cancelled_at IS NULL DO NOTHING"
        )
        .insert()
        .await?;
        if added.rows_affected() == 0 {
            invalid!(email => ALREADY_INVITED);
        }
        let sent = Event::InvitationSent {
            invitation: id,
            email,
            role: &role_name,
            by: By::Admin,
        };
        activity::record(tx, company, Some(admin_id), &sent).await?;
        Ok((company_name(tx, company).await?, role_name))
    })
    .await?;

    count_send(admin_id).await?;
    send_email(
        email,
        InvitationEmail::new(
            name,
            &admin.name,
            &company_name,
            &role_name,
            expires_at,
            &token.plain,
        ),
    )
    .await
}

/// Send `invitation` again with a new link and a new expiry, as the company
/// admin `admin`. The old link stops working.
///
/// # Errors
///
/// 403 when `admin` is not a company admin; 404 when the company has no such
/// open invitation; a validation error when `admin` has sent their hour's
/// invitations; or a query's error.
pub async fn resend(
    _reentered: &Reentered,
    company: Ulid,
    admin: &User,
    invitation: Ulid,
) -> laravel::Result<()> {
    check_sends(admin.id).await?;
    let token = Token::new();
    let (sent_at, expires_at) = sent_and_expiry();
    let admin_id = admin.id;

    let (email, name, company_name, role_name) = abilities::within_requiring(company, admin_id, Ability::Admin, async |tx| {
        let Some(row) = db::query!(
            tx,
            "UPDATE invitations i
             SET token_hash = {token.hash}, sent_at = to_timestamp({sent_at}), expires_at = to_timestamp({expires_at})
             FROM roles r
             WHERE i.id = {invitation} AND i.accepted_at IS NULL AND i.cancelled_at IS NULL
               AND r.company_id = i.company_id AND r.id = i.role_id
             RETURNING i.email, i.name, r.name AS role"
        )
        .select_one()
        .await?
        else {
            laravel::abort!(404);
        };
        let email: String = row.try_get("email")?;
        let name: String = row.try_get("name")?;
        let role: String = row.try_get("role")?;
        let resent = Event::InvitationResent {
            invitation,
            email: &email,
            role: &role,
            by: By::Admin,
        };
        activity::record(tx, company, Some(admin_id), &resent).await?;
        Ok((email, name, company_name(tx, company).await?, role))
    })
    .await?;

    count_send(admin_id).await?;
    send_email(
        &email,
        InvitationEmail::new(
            &name,
            &admin.name,
            &company_name,
            &role_name,
            expires_at,
            &token.plain,
        ),
    )
    .await
}

/// Cancel `invitation`, as the company admin `admin`: its link stops
/// working.
///
/// # Errors
///
/// 403 when `admin` is not a company admin; 404 when the company has no such
/// open invitation; or a query's error.
pub async fn cancel(company: Ulid, admin: i64, invitation: Ulid) -> laravel::Result<()> {
    let at = now();
    abilities::within_requiring(company, admin, Ability::Admin, async |tx| {
        let Some(row) = db::query!(
            tx,
            "UPDATE invitations i SET cancelled_at = to_timestamp({at})
             FROM roles r
             WHERE i.id = {invitation} AND i.accepted_at IS NULL AND i.cancelled_at IS NULL
               AND r.company_id = i.company_id AND r.id = i.role_id
             RETURNING i.email, r.name AS role"
        )
        .select_one()
        .await?
        else {
            laravel::abort!(404);
        };
        let email: String = row.try_get("email")?;
        let role: String = row.try_get("role")?;
        let cancelled = Event::InvitationCancelled {
            invitation,
            email: &email,
            role: &role,
            by: By::Admin,
        };
        activity::record(tx, company, Some(admin), &cancelled).await
    })
    .await
}

/// Our staff invite a company's first admin from the console (D-145).
/// Returns `Ok(false)` when the company has members or an open invitation
/// already, and 404 when there is no such company.
///
/// # Errors
///
/// A validation error when `staff` has sent their hour's invitations; 404
/// for an unknown company; 422 for a suspended one; or a query's error.
pub async fn invite_first_admin(
    _reentered: &Reentered,
    company: Ulid,
    staff: i64,
    email: &str,
    name: &str,
) -> laravel::Result<bool> {
    check_sends(staff).await?;
    let token = Token::new();
    let (sent_at, expires_at) = sent_and_expiry();
    let id = str::ulid();

    let outcome: Option<String> = db::query!(
        "SELECT console_invite_first_admin({company}, {id}, {email}, {name}, {token.hash}, {staff},
                                           to_timestamp({sent_at}), to_timestamp({expires_at}))"
    )
    .scalar()
    .await?;
    match outcome.as_deref() {
        Some("sent") => {}
        Some("has_members" | "invited") => return Ok(false),
        Some("suspended") => laravel::abort!(422, "Reactivate the company before inviting anyone."),
        _ => laravel::abort!(404),
    }

    count_send(staff).await?;
    let (company_name, role) = first_admin_names(company).await?;
    send_email(
        email,
        InvitationEmail::new(
            name,
            RECORDANT,
            &company_name,
            &role,
            expires_at,
            &token.plain,
        ),
    )
    .await?;
    Ok(true)
}

/// Re-send a company's open first-admin invitation from the console.
///
/// # Errors
///
/// 404 when the company has no open first-admin invitation; a validation
/// error when `staff` has sent their hour's invitations; or a query's error.
pub async fn resend_first_admin(
    _reentered: &Reentered,
    company: Ulid,
    staff: i64,
) -> laravel::Result<()> {
    check_sends(staff).await?;
    let token = Token::new();
    let (sent_at, expires_at) = sent_and_expiry();

    let Some(row) = db::query!(
        "SELECT invitee_email, invitee_name
         FROM console_resend_first_admin({company}, {token.hash}, {staff},
                                         to_timestamp({sent_at}), to_timestamp({expires_at}))"
    )
    .select_one()
    .await?
    else {
        laravel::abort!(404);
    };
    let email: String = row.try_get("invitee_email")?;
    let name: String = row.try_get("invitee_name")?;

    count_send(staff).await?;
    let (company_name, role) = first_admin_names(company).await?;
    send_email(
        &email,
        InvitationEmail::new(
            &name,
            RECORDANT,
            &company_name,
            &role,
            expires_at,
            &token.plain,
        ),
    )
    .await
}

/// Cancel a company's open first-admin invitation from the console.
///
/// # Errors
///
/// 404 when there is none; or a query's error.
pub async fn cancel_first_admin(company: Ulid, staff: i64) -> laravel::Result<()> {
    let at = now();
    let found: Option<bool> =
        db::query!("SELECT console_cancel_first_admin({company}, {staff}, to_timestamp({at}))")
            .scalar()
            .await?;
    if found != Some(true) {
        laravel::abort!(404);
    }
    Ok(())
}

/// The company's name and its Admin role's name, for a first-admin email.
/// Read through the console's own listing and the preset name: the console
/// reads nothing else of a company.
async fn first_admin_names(company: Ulid) -> laravel::Result<(String, String)> {
    let name: Option<String> =
        db::query!("SELECT name FROM console_companies() WHERE id = {company}")
            .scalar()
            .await?;
    Ok((
        name.ok_or_else(|| laravel::Error::msg("the company is gone"))?,
        "Admin".to_owned(),
    ))
}

/// An open invitation, as its link page shows it.
#[derive(Debug, Clone, Serialize)]
pub struct Opened {
    #[serde(skip)]
    pub company_id: Ulid,
    pub company: String,
    /// Who sent it: a company admin's name, "Recordant" for our staff, or
    /// `None` when the sender has since left the company.
    pub inviter: Option<String>,
    pub role: String,
    pub email: String,
    pub name: String,
    pub expires_at: String,
}

/// The company a link's token is for, if any.
async fn company_of(token: &str) -> laravel::Result<Option<Ulid>> {
    let hash = hash(token);
    db::query!("SELECT invitation_company({hash})")
        .scalar::<Option<Ulid>>()
        .await
        .map(Option::flatten)
}

/// The open invitation a link names, or `None` when the link no longer works:
/// used, cancelled, re-sent, expired, unknown, or its company is suspended.
///
/// # Errors
///
/// Returns a query's error.
pub async fn open(token: &str) -> laravel::Result<Option<Opened>> {
    let Some(company) = company_of(token).await? else {
        return Ok(None);
    };
    let hash = hash(token);
    let at = now();
    tenancy::within(company, async |tx| {
        let Some(row) = db::query!(
            tx,
            "SELECT c.name AS company, r.name AS role, i.email, i.name, i.by_staff, u.name AS inviter,
                    to_char(i.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS expires_at
             FROM invitations i
             JOIN companies c ON c.id = i.company_id
             JOIN roles r ON r.company_id = i.company_id AND r.id = i.role_id
             LEFT JOIN users u ON u.id = i.invited_by
             WHERE i.token_hash = {hash} AND i.accepted_at IS NULL AND i.cancelled_at IS NULL
               AND i.expires_at > to_timestamp({at})"
        )
        .select_one()
        .await?
        else {
            return Ok(None);
        };
        let by_staff: bool = row.try_get("by_staff")?;
        Ok(Some(Opened {
            company_id: company,
            company: row.try_get("company")?,
            inviter: if by_staff {
                Some(RECORDANT.to_owned())
            } else {
                row.try_get("inviter")?
            },
            role: row.try_get("role")?,
            email: row.try_get("email")?,
            name: row.try_get("name")?,
            expires_at: row.try_get("expires_at")?,
        }))
    })
    .await
}

/// Take the open invitation `hash` names for `user`: make them a member in
/// its role, end the invitation and log it. Returns who must be told, once
/// this has committed, that the role opens a Confidential folder (W7.1,
/// D-165). `None` when the link no longer works.
async fn take(
    tx: &mut Transaction<'_>,
    company: Ulid,
    hash: &str,
    user: i64,
) -> laravel::Result<Option<Notices>> {
    let at = now();
    let Some(row) = db::query!(
        tx,
        "UPDATE invitations i SET accepted_at = to_timestamp({at}), accepted_by = {user}
         FROM roles r
         WHERE i.token_hash = {hash} AND i.accepted_at IS NULL AND i.cancelled_at IS NULL
           AND i.expires_at > to_timestamp({at})
           AND r.company_id = i.company_id AND r.id = i.role_id
         RETURNING i.id, i.email, i.role_id, i.by_staff, i.invited_by, r.name AS role"
    )
    .select_one()
    .await?
    else {
        return Ok(None);
    };
    let id: Ulid = row.try_get("id")?;
    let email: String = row.try_get("email")?;
    let role_id: Ulid = row.try_get("role_id")?;
    let role: String = row.try_get("role")?;
    let by_staff: bool = row.try_get("by_staff")?;
    let inviter: i64 = row.try_get("invited_by")?;

    db::query!(
        tx,
        "INSERT INTO memberships (company_id, user_id, role_id) VALUES ({company}, {user}, {role_id})"
    )
    .insert()
    .await?;
    // Nobody from outside it any more, if they were (W12.2, D-250).
    portal::works_here_now(tx, company, user, user).await?;
    let accepted = Event::InvitationAccepted {
        invitation: id,
        email: &email,
        role: &role,
        by: if by_staff { By::Staff } else { By::Admin },
    };
    activity::record(tx, company, Some(user), &accepted).await?;
    let cause = Cause::Joined(&role);
    confidential::newly_open(tx, inviter, user, &HashSet::new(), cause)
        .await
        .map(Some)
}

/// A new person accepts: their account is created with `name` and
/// `password`, their address verified, and they join the company. Returns
/// their account's id, or `None` when the link no longer works or the
/// address has an account by now (that person signs in to join).
///
/// # Errors
///
/// Returns a query's error. Nothing is kept on error.
pub async fn accept_as_new_person(
    token: &str,
    name: &str,
    password: &Password,
) -> laravel::Result<Option<i64>> {
    let Some(opened) = open(token).await? else {
        return Ok(None);
    };
    let hash = hash(token);
    let password = hash::make(password).await?;
    let email = opened.email.clone();

    let joined = tenancy::before_joining(
        opened.company_id,
        async |tx| User::create_invited(tx, name, &email, &password).await,
        async |tx, created| {
            let Some(user) = created else {
                return Ok(None);
            };
            let Some(notices) = take(tx, opened.company_id, &hash, user).await? else {
                // Used or cancelled since it was read: no account either.
                laravel::abort!(409, GONE);
            };
            Ok(Some((user, notices)))
        },
    )
    .await;
    match joined {
        Err(error) if error.status().as_u16() == 409 => Ok(None),
        Err(error) => Err(error),
        Ok(None) => Ok(None),
        Ok(Some((user, notices))) => {
            notices.send().await;
            Ok(Some(user))
        }
    }
}

/// What happened when someone signed in followed a link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Joining {
    /// Joined this company, named so the page can say which (W1.5).
    Joined {
        company_id: Ulid,
        company: String,
    },
    /// The link no longer works.
    Gone,
    /// The invitation is for another address.
    NotForYou,
    /// Our staff never join a company (D-139).
    Staff,
    AlreadyMember,
}

/// Someone signed in joins the company a link invites them to: the link
/// must be for their address. Their address counts as verified: the link
/// came to it.
///
/// # Errors
///
/// Returns a query's error.
pub async fn join(token: &str, user: &User) -> laravel::Result<Joining> {
    if user.is_staff {
        return Ok(Joining::Staff);
    }
    let Some(opened) = open(token).await? else {
        return Ok(Joining::Gone);
    };
    if opened.email != user.email {
        return Ok(Joining::NotForYou);
    }
    let hash = hash(token);
    let user_id = user.id;
    let mut told = Notices::default();
    let joining = tenancy::within(opened.company_id, async |tx| {
        let active: Option<bool> = db::query!(
            tx,
            "SELECT deactivated_at IS NULL FROM memberships WHERE user_id = {user_id}"
        )
        .scalar()
        .await?;
        match active {
            Some(true) => return Ok(Joining::AlreadyMember),
            // An admin reactivates them; a link does not (W7.1).
            Some(false) => return Ok(Joining::Gone),
            None => {}
        }
        let Some(notices) = take(tx, opened.company_id, &hash, user_id).await? else {
            return Ok(Joining::Gone);
        };
        told = notices;
        // A member now, so visible inside the guard.
        db::query!(
            tx,
            "UPDATE users SET email_verified_at = coalesce(email_verified_at, now()) WHERE id = {user_id}"
        )
        .update()
        .await?;
        Ok(Joining::Joined {
            company_id: opened.company_id,
            company: opened.company.clone(),
        })
    })
    .await?;
    told.send().await;
    Ok(joining)
}
