//! Sign-in in two steps: password, then a code from an authenticator app or
//! one of the person's recovery codes (W1.6, D-144).
//!
//! The password step does not log the user in. It records a pending user in
//! the session for five minutes; only a valid code (or, on first sign-in,
//! enrolling an authenticator app) completes `auth.login`. Remember-me is not
//! offered, so `SESSION_LIFETIME=60` is a hard 60-minute idle timeout.

use laravel::auth::{Auth, EmailVerification, MustVerifyEmail};
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::mail;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{ValidRequest, invalid};

use crate::http::handlers::inbox;
use crate::mail::RecoveryCodeUsed;
use crate::models::User;
use crate::{lockout, mfa, recovery, reentry, sessions, tenancy};

const PENDING_USER: &str = "mfa.pending_user";
const PENDING_SINCE: &str = "mfa.pending_since";
const SETUP_SECRET: &str = "mfa.setup_secret";
const PENDING_SECONDS: u64 = 5 * 60;

#[laravel::input]
#[validate(anyone)]
pub struct Login {
    #[transform(lowercase)]
    #[validate(required, email)]
    email: String,
    #[validate(required)]
    password: Password,
}

#[laravel::input]
#[validate(anyone)]
pub struct Code {
    #[validate(required, max_length(16))]
    code: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct RecoveryCode {
    #[validate(required, max_length(32))]
    code: String,
}

#[laravel::auth::page(login)]
pub async fn show_login() -> Page {
    inertia::render("auth/Login", ())
}

pub async fn login(
    auth: Auth<User>,
    session: Session,
    login: ValidRequest<Login>,
) -> laravel::Result<Redirect> {
    let ip = login.request().ip().to_string();

    lockout::check(&login.email, &ip).await??;
    if lockout::locked(&login.email).await? {
        invalid!(email => lockout::LOCKED);
    }

    let Some(user) = auth.validate(&login.email, &login.password).await? else {
        count_failure(&login.email, &ip).await?;
        invalid!(email => "These credentials do not match our records.");
    };

    lockout::passed(&login.email, &ip).await?;

    // Only after the right password, so it says nothing about who has an
    // account (W1.3). A suspended company's people stop here (W1.1).
    if tenancy::is_suspended(user.id).await? {
        invalid!(email => tenancy::SUSPENDED);
    }

    session.regenerate()?;
    session.forget(SETUP_SECRET);
    session.put(PENDING_USER, user.id);
    session.put(PENDING_SINCE, mfa::now());

    if user.mfa_confirmed_at.is_some() {
        Ok(Redirect::to("/login/mfa"))
    } else {
        Ok(Redirect::to("/mfa/setup"))
    }
}

/// The user who passed the password step in the last five minutes, if any.
async fn pending_user(session: &Session) -> laravel::Result<Option<User>> {
    let (Some(id), Some(since)) = (
        session.get::<i64>(PENDING_USER),
        session.get::<u64>(PENDING_SINCE),
    ) else {
        return Ok(None);
    };

    if mfa::now().saturating_sub(since) > PENDING_SECONDS {
        forget_pending(session);
        return Ok(None);
    }

    User::query().filter(User::id.eq(id)).first().await
}

/// Count a wrong password or code (W1.3). When it locks the address, the
/// lock is logged; the Security log (W1.10) will take this event.
async fn count_failure(email: &str, ip: &str) -> laravel::Result<()> {
    if lockout::failed(email, ip).await? {
        let user = User::query().filter(User::email.eq(email)).first().await?;
        tracing::warn!(
            target: "recordant::security",
            user_id = user.map(|user| user.id),
            ip,
            "sign-in locked after repeated failures"
        );
    }
    Ok(())
}

/// At a code step: a locked address goes back to the start.
async fn refuse_if_locked(session: &Session, user: &User) -> laravel::Result<()> {
    if lockout::locked(&user.email).await? {
        forget_pending(session);
        invalid!(code => lockout::LOCKED);
    }
    Ok(())
}

fn forget_pending(session: &Session) {
    session.forget(PENDING_USER);
    session.forget(PENDING_SINCE);
    session.forget(SETUP_SECRET);
}

async fn finish(
    auth: &Auth<User>,
    verification: &EmailVerification<User>,
    session: &Session,
    user: &User,
) -> laravel::Result<Redirect> {
    forget_pending(session);
    auth.login(user).await?;
    sessions::start(session);
    // The password was just checked: the ten minutes of a re-entry start
    // too (D-143).
    reentry::record(session);
    lockout::signed_in(&user.email).await?;

    // Company pages wait for a verified address (W1.3); the first link goes
    // out now, so it is waiting in their inbox.
    if !user.has_verified_email() {
        verification.send_link(user).await?;
    }

    // Our staff work in the console, not in a company (W1.1).
    if user.is_staff {
        return Ok(Redirect::to("/console"));
    }

    Ok(Redirect::intended(inbox::show, ()))
}

/// Accept `step` once: the update succeeds only if no newer step was used.
async fn claim_step(user_id: i64, step: i64) -> laravel::Result<bool> {
    let claimed = db::query!(
        "UPDATE users SET mfa_last_step = {step}
         WHERE id = {user_id} AND (mfa_last_step IS NULL OR mfa_last_step < {step})"
    )
    .update()
    .await?;

    Ok(claimed == 1)
}

async fn throttle(user_id: i64) -> laravel::Result<(String, Limit)> {
    let limit = Limit::per_minute(5);
    let key = format!("mfa:{user_id}");
    rate_limit::check(&key, limit).await??;

    Ok((key, limit))
}

pub async fn show_challenge(session: Session) -> laravel::Result<Response> {
    match pending_user(&session).await? {
        Some(user) if user.mfa_confirmed_at.is_some() => {
            Ok(inertia::render("auth/MfaChallenge", ()).into_response())
        }
        Some(_) => Ok(Redirect::to("/mfa/setup").into_response()),
        None => Ok(Redirect::to("/login").into_response()),
    }
}

pub async fn verify_challenge(
    auth: Auth<User>,
    verification: EmailVerification<User>,
    session: Session,
    form: ValidRequest<Code>,
) -> laravel::Result<Redirect> {
    let Some(user) = pending_user(&session).await? else {
        return Ok(Redirect::to("/login"));
    };
    refuse_if_locked(&session, &user).await?;
    let Some(stored) = user
        .mfa_secret
        .as_deref()
        .filter(|_| user.mfa_confirmed_at.is_some())
    else {
        return Ok(Redirect::to("/mfa/setup"));
    };

    let (key, limit) = throttle(user.id).await?;
    let secret = mfa::decrypt(stored)?;

    let step = mfa::verify(&secret, &form.code, user.mfa_last_step, mfa::now())?;
    let accepted = match step {
        Some(step) => claim_step(user.id, step).await?,
        None => false,
    };

    if !accepted {
        rate_limit::hit(&key, limit).await?;
        count_failure(&user.email, &form.request().ip().to_string()).await?;
        invalid!(code => "That code isn't valid. Check your authenticator app and try again.");
    }

    rate_limit::clear(&key).await?;
    finish(&auth, &verification, &session, &user).await
}

/// The second step with a recovery code in place of the app (D-144). Wrong
/// codes count like wrong app codes, and every use is emailed to the person.
pub async fn verify_recovery(
    auth: Auth<User>,
    verification: EmailVerification<User>,
    session: Session,
    form: ValidRequest<RecoveryCode>,
) -> laravel::Result<Redirect> {
    let Some(user) = pending_user(&session).await? else {
        return Ok(Redirect::to("/login"));
    };
    refuse_if_locked(&session, &user).await?;

    let (key, limit) = throttle(user.id).await?;

    if !recovery::consume(user.id, &form.code).await? {
        rate_limit::hit(&key, limit).await?;
        count_failure(&user.email, &form.request().ip().to_string()).await?;
        invalid!(code => "That recovery code isn't valid, or it was used already.");
    }

    rate_limit::clear(&key).await?;
    let remaining = recovery::remaining(user.id).await?;
    tracing::info!(
        target: "recordant::security",
        user_id = user.id,
        remaining,
        "signed in with a recovery code"
    );
    mail::to(&user)
        .queue(RecoveryCodeUsed::new(&user.name, remaining))
        .await?;

    finish(&auth, &verification, &session, &user).await
}

pub async fn show_setup(session: Session) -> laravel::Result<Response> {
    let Some(user) = pending_user(&session).await? else {
        return Ok(Redirect::to("/login").into_response());
    };
    if user.mfa_confirmed_at.is_some() {
        return Ok(Redirect::to("/login/mfa").into_response());
    }

    let secret = match session.get::<String>(SETUP_SECRET) {
        Some(secret) => secret,
        None => {
            let secret = mfa::new_secret();
            session.put(SETUP_SECRET, &secret);
            secret
        }
    };

    Ok(inertia::render(
        "auth/MfaSetup",
        props! {
            qr => mfa::qr_data_url(&secret, &user.email)?,
            secret => secret,
        },
    )
    .into_response())
}

pub async fn confirm_setup(
    auth: Auth<User>,
    verification: EmailVerification<User>,
    session: Session,
    form: ValidRequest<Code>,
) -> laravel::Result<Redirect> {
    let Some(user) = pending_user(&session).await? else {
        return Ok(Redirect::to("/login"));
    };
    refuse_if_locked(&session, &user).await?;
    let Some(secret) = session.get::<String>(SETUP_SECRET) else {
        return Ok(Redirect::to("/mfa/setup"));
    };

    let (key, limit) = throttle(user.id).await?;

    let Some(step) = mfa::verify(&secret, &form.code, None, mfa::now())? else {
        rate_limit::hit(&key, limit).await?;
        count_failure(&user.email, &form.request().ip().to_string()).await?;
        invalid!(code => "That code isn't valid. Check the code in your authenticator app and try again.");
    };

    let encrypted = mfa::encrypt(&secret)?;
    db::query!(
        "UPDATE users SET mfa_secret = {encrypted}, mfa_confirmed_at = now(), mfa_last_step = {step}
         WHERE id = {user.id} AND mfa_confirmed_at IS NULL"
    )
    .update()
    .await?;

    rate_limit::clear(&key).await?;
    finish(&auth, &verification, &session, &user).await
}

pub async fn logout(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout().await?;
    inertia.clear_history();

    Ok(Redirect::to("/"))
}
