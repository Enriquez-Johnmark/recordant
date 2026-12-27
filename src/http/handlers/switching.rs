//! Switching company (W1.5, D-146). A person in several companies moves to
//! another of their active companies on a "Switch to …" page, which asks for
//! a fresh second step every time, switching back included:
//!
//! - a passkey first, then the authenticator code; never a recovery code
//!   (the person signs out and signs in with one instead);
//! - wrong codes and refused passkeys are slowed and count toward the
//!   sign-in lockout (W1.3); the try that locks the address also signs this
//!   session out, as a wrong password re-entry does (D-143);
//! - a switch lands on the new company's Inbox and ends any password
//!   re-entry, so the next dangerous action asks for the password again.
//!
//! A company that requires another way of signing in than this session's
//! (W15.8, D-221) is reached by signing out and in again, and the page says
//! so.
//!
//! Any company that is not one of the person's other active companies is a
//! 404: another person's company looks the same as one that does not exist.

use laravel::auth::{Auth, Authenticated};
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::rate_limit;
use laravel::str::Ulid;
use laravel::validation::{ValidRequest, invalid};
use serde_json::Value;

use crate::http::handlers::auth;
use crate::models::User;
use crate::security::{self, Event, Reason};
use crate::tenancy::{self, Named};
use crate::{lockout, passkeys, reentry};

/// The passkey ceremony of a switch, sealed in the session.
const PASSKEY_SWITCH: &str = "switch.passkey";

/// What a wrong app code is told.
pub const WRONG_CODE: &str = "That code isn't valid. Check your authenticator app and try again.";
/// What a refused passkey is told.
pub const WRONG_PASSKEY: &str =
    "Your passkey wasn't accepted. Try again, or use your authenticator app.";

#[laravel::input]
#[validate(authenticated)]
pub struct SwitchCode {
    #[validate(required, max_length(16))]
    code: String,
}

/// The browser's answer to the switch's passkey ceremony, as JSON.
#[laravel::input]
#[validate(authenticated)]
pub struct SwitchPasskey {
    #[validate(required, max_length(16384))]
    credential: String,
}

/// The company being left and the one asked for, if the person may switch
/// to it.
async fn target(session: &Session, user: &User, company: Ulid) -> laravel::Result<(Named, Named)> {
    let Some((current, others)) = tenancy::working(session, user.id).await? else {
        laravel::abort!(404);
    };
    match others.into_iter().find(|other| other.id == company) {
        Some(to) => Ok((current, to)),
        None => laravel::abort!(404),
    }
}

pub async fn show(
    session: Session,
    Authenticated(user): Authenticated<User>,
    Params(company): Params<Ulid>,
) -> laravel::Result<Response> {
    let (current, to) = target(&session, &user, company).await?;

    Ok(inertia::render(
        "companies/Switch",
        props! {
            company => to,
            current => current.name,
            passkey => passkeys::count(user.id).await? > 0,
            app => user.mfa_confirmed_at.is_some(),
            // When the company requires another way of signing in than this
            // session's, only signing in again leads there (W15.8).
            asks => tenancy::asks_otherwise(&session, user.id, company).await?,
        },
    )
    .into_response())
}

/// The switch with a code from the authenticator app.
pub async fn verify_code(
    auth: Auth<User>,
    session: Session,
    Authenticated(user): Authenticated<User>,
    Params(company): Params<Ulid>,
    form: ValidRequest<SwitchCode>,
) -> laravel::Result<Response> {
    let (from, to) = target(&session, &user, company).await?;
    if let Some(asked) = tenancy::asks_otherwise(&session, user.id, company).await? {
        invalid!(code => asked);
    }
    // A locked address is refused before anything is checked.
    if lockout::locked(&user.email).await? {
        invalid!(code => lockout::LOCKED);
    }
    let Some(stored) = user
        .mfa_secret
        .as_deref()
        .filter(|_| user.mfa_confirmed_at.is_some())
    else {
        invalid!(code => "There's no authenticator app on your account. Use your passkey instead.");
    };

    let (key, limit) = auth::throttle(user.id).await?;
    if !auth::app_code_accepted(&user, stored, &form.code).await? {
        rate_limit::hit(&key, limit).await?;
        let ip = form.request().ip().to_string();
        if refused(&user, &from, &to, &ip).await? {
            return Ok(reentry::sign_out_locked(&auth).await?.into_response());
        }
        invalid!(code => WRONG_CODE);
    }

    rate_limit::clear(&key).await?;
    switched(&session, &user, &from, &to).await
}

/// Options for the browser to answer with one of the person's passkeys.
pub async fn passkey_options(
    session: Session,
    Authenticated(user): Authenticated<User>,
    Params(company): Params<Ulid>,
) -> laravel::Result<Json<Value>> {
    target(&session, &user, company).await?;
    if let Some(asked) = tenancy::asks_otherwise(&session, user.id, company).await? {
        invalid!(credential => asked);
    }
    if lockout::locked(&user.email).await? {
        invalid!(credential => lockout::LOCKED);
    }
    auth::throttle(user.id).await?;

    auth::start_passkey(&session, &user, PASSKEY_SWITCH).await
}

/// The switch with a passkey.
pub async fn verify_passkey(
    auth: Auth<User>,
    session: Session,
    Authenticated(user): Authenticated<User>,
    Params(company): Params<Ulid>,
    form: ValidRequest<SwitchPasskey>,
) -> laravel::Result<Response> {
    let (from, to) = target(&session, &user, company).await?;
    if lockout::locked(&user.email).await? {
        invalid!(credential => lockout::LOCKED);
    }
    let (key, limit) = auth::throttle(user.id).await?;

    if !auth::passkey_accepted(&session, &user, PASSKEY_SWITCH, &form.credential).await? {
        rate_limit::hit(&key, limit).await?;
        let ip = form.request().ip().to_string();
        if refused(&user, &from, &to, &ip).await? {
            return Ok(reentry::sign_out_locked(&auth).await?.into_response());
        }
        invalid!(credential => WRONG_PASSKEY);
    }

    rate_limit::clear(&key).await?;
    switched(&session, &user, &from, &to).await
}

/// A refused switch step: logged, and counted toward the sign-in lockout.
/// True when it locked the address.
async fn refused(user: &User, from: &Named, to: &Named, ip: &str) -> laravel::Result<bool> {
    security::record_or_report(Event::SwitchRefused {
        user: user.id,
        from: from.id,
        to: to.id,
        reason: Reason::WrongCode,
    })
    .await;
    auth::count_failure(&user.email, ip).await
}

/// The second step passed: the person works in `to` from now on. The whole
/// app reloads on the new company's Inbox, and the browser's history of the
/// old company's pages is cleared, so the back button shows none of them.
/// A redirect would not do: the browser would follow it with the old
/// company's mark, and be refused as an old tab.
async fn switched(
    session: &Session,
    user: &User,
    from: &Named,
    to: &Named,
) -> laravel::Result<Response> {
    // The company may have been suspended, or the membership removed, while
    // the person was on the page.
    if tenancy::switch_to(session, user.id, to.id).await?.is_none() {
        laravel::abort!(404);
    }
    reentry::forget(session);
    // Written after the switch, which answers an error without its row
    // (D-148).
    security::record(Event::Switched {
        user: user.id,
        from: from.id,
        to: to.id,
    })
    .await?;
    // The Inbox shows its messages as a toast.
    inertia::flash("toast", format!("You're now working in {}.", to.name))?;
    inertia::clear_history()?;
    Ok(inertia::location("/inbox")?.into_response())
}
