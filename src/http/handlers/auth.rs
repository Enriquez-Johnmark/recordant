//! Sign-in in two steps: password, then a code from an authenticator app or
//! one of the person's recovery codes (W1.6, D-144).
//!
//! The password step does not log the user in. It records a pending user in
//! the session for five minutes; only a valid code (or, on first sign-in,
//! enrolling an authenticator app) completes `auth.login`. A person who has
//! never had recovery codes is shown ten after that step, and is signed in
//! once they say they have saved them (D-144). Remember-me is not
//! offered, so `SESSION_LIFETIME=60` is a hard 60-minute idle timeout.

use laravel::auth::{Auth, EmailVerification, MustVerifyEmail};
use laravel::crypt;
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
const UNSAVED_CODES: &str = "mfa.unsaved_codes";
const PENDING_SECONDS: u64 = 5 * 60;
/// Time to write down the recovery codes, once the second step is passed.
const SAVING_SECONDS: u64 = 15 * 60;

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
pub struct SavedCodes {
    #[validate(accepted)]
    saved: bool,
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
    // Nothing from an earlier, unfinished sign-in in this browser carries
    // over to this person: not an enrolment, not a passed second step.
    forget_pending(&session);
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

    let window = if session.get::<String>(UNSAVED_CODES).is_some() {
        SAVING_SECONDS
    } else {
        PENDING_SECONDS
    };
    if mfa::now().saturating_sub(since) > window {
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
    session.forget(UNSAVED_CODES);
}

/// The second step is passed. Someone who has never had recovery codes gets
/// ten now, kept encrypted in the session until they say they have saved
/// them; everyone else is signed in.
async fn second_step_passed(
    auth: &Auth<User>,
    verification: &EmailVerification<User>,
    session: &Session,
    user: &User,
) -> laravel::Result<Redirect> {
    if recovery::has_any(user.id).await? {
        return finish(auth, verification, session, user).await;
    }

    // Kept with the person's id, so they never serve anyone else.
    session.put(
        UNSAVED_CODES,
        crypt::encrypt((user.id, recovery::new_codes()))?,
    );
    session.put(PENDING_SINCE, mfa::now());
    Ok(Redirect::to("/mfa/recovery-codes"))
}

/// The codes waiting to be saved, for the pending user.
async fn unsaved_codes(session: &Session) -> laravel::Result<Option<(User, Vec<String>)>> {
    let Some(user) = pending_user(session).await? else {
        return Ok(None);
    };
    let Some(stored) = session.get::<String>(UNSAVED_CODES) else {
        return Ok(None);
    };

    // A second lock behind the password step's clearing: only the person
    // whose second step made the codes can save them.
    let (owner, codes): (i64, Vec<String>) = crypt::decrypt(&stored)?;
    if owner != user.id {
        return Ok(None);
    }

    Ok(Some((user, codes)))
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
    second_step_passed(&auth, &verification, &session, &user).await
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

/// The new recovery codes, shown once before the person is signed in.
pub async fn show_recovery_codes(session: Session) -> laravel::Result<Response> {
    match unsaved_codes(&session).await? {
        Some((_, codes)) => {
            Ok(inertia::render("auth/RecoveryCodes", props! { codes => codes }).into_response())
        }
        None => Ok(Redirect::to("/login").into_response()),
    }
}

/// "I've saved these": the codes start to work and the person is signed in.
pub async fn save_recovery_codes(
    auth: Auth<User>,
    verification: EmailVerification<User>,
    session: Session,
    _form: ValidRequest<SavedCodes>,
) -> laravel::Result<Redirect> {
    let Some((user, codes)) = unsaved_codes(&session).await? else {
        return Ok(Redirect::to("/login"));
    };

    recovery::store(user.id, &codes).await?;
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
    second_step_passed(&auth, &verification, &session, &user).await
}

pub async fn logout(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout().await?;
    inertia.clear_history();

    Ok(Redirect::to("/"))
}
