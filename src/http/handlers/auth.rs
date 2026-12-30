//! Sign-in in two steps: password, or a Google or Microsoft account in its
//! place (W15.8, `single_sign_on.rs`), then a passkey, a code from an
//! authenticator app or one of the person's recovery codes (W1.6, D-144).
//!
//! The password step does not log the user in. It records a pending user in
//! the session for five minutes; only a passed second step (or, on first
//! sign-in, adding a passkey or an authenticator app) completes `auth.login`. A person who has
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
use serde_json::Value;
use webauthn_rs::prelude::{
    PasskeyAuthentication, PasskeyRegistration, PublicKeyCredential, RegisterPublicKeyCredential,
};

use crate::http::handlers::{inbox, single_sign_on as sso};
use crate::mail::RecoveryCodeUsed;
use crate::models::User;
use crate::security::{self, Event, Factor, Reason};
use crate::single_sign_on::{self, Arrival, Provider, With};
use crate::{lockout, mfa, passkeys, recovery, reentry, sessions, tenancy};

const PENDING_USER: &str = "mfa.pending_user";
const PENDING_SINCE: &str = "mfa.pending_since";
const SETUP_SECRET: &str = "mfa.setup_secret";
const UNSAVED_CODES: &str = "mfa.unsaved_codes";
/// A passkey ceremony waiting for the browser's answer, sealed.
const PASSKEY_SIGN_IN: &str = "mfa.passkey_sign_in";
const PASSKEY_SETUP: &str = "mfa.passkey_setup";
/// The Google or Microsoft account that took the place of the password.
const PENDING_ARRIVAL: &str = "mfa.pending_arrival";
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

/// The browser's answer to a passkey ceremony, as JSON.
#[laravel::input]
#[validate(anyone)]
pub struct PasskeyAnswer {
    #[validate(required, max_length(16384))]
    credential: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct NewPasskey {
    #[validate(required, max_length(60))]
    name: String,
    #[validate(required, max_length(16384))]
    credential: String,
}

#[laravel::auth::page(login)]
pub async fn show_login(request: Request) -> Page {
    let page = inertia::render("auth/Login", props! { providers => Provider::offered() });
    match sessions::was_left_alone(&request) {
        Some(message) => page.flash("left_alone", message),
        None => page,
    }
}

pub async fn login(
    auth: Auth<User>,
    session: Session,
    login: ValidRequest<Login>,
) -> laravel::Result<Redirect> {
    let ip = login.request().ip().to_string();

    // A request refused by the rate limit writes no Security log row: a
    // flood would write one per request, unbounded. The failures that led
    // to the limit are logged (W1.10, D-148).
    lockout::check(&login.email, &ip).await??;
    if lockout::locked(&login.email).await? {
        security::record_or_report(Event::PasswordRefused {
            user: account_id(&login.email).await?,
            reason: Reason::Locked,
        })
        .await;
        invalid!(email => lockout::LOCKED);
    }

    let Some(user) = auth.validate(&login.email, &login.password).await? else {
        // The typed address is never logged, only whose account it is
        // (D-148).
        security::record_or_report(Event::PasswordRefused {
            user: account_id(&login.email).await?,
            reason: Reason::WrongPassword,
        })
        .await;
        count_failure(&login.email, &ip).await?;
        invalid!(email => "These credentials do not match our records.");
    };

    lockout::passed(&login.email, &ip).await?;

    // Only after the right password, so it says nothing about who has an
    // account (W1.3).
    if let Some((reason, said)) = kept_out(user.id, None).await? {
        security::record_or_report(Event::PasswordRefused {
            user: Some(user.id),
            reason,
        })
        .await;
        invalid!(email => said);
    }
    security::record(Event::PasswordAccepted { user: user.id }).await?;
    first_step_passed(&session, &user, None).await
}

/// Why someone who proved who they are does not sign in, and what they are
/// told. `with` is what they came with, none for a password.
pub(crate) async fn kept_out(
    user: i64,
    with: Option<&With>,
) -> laravel::Result<Option<(Reason, String)>> {
    // A suspended company's people (W1.1).
    if tenancy::is_suspended(user).await? {
        return Ok(Some((
            Reason::CompanySuspended,
            tenancy::SUSPENDED.to_owned(),
        )));
    }
    // Someone their company deactivated (W7.1, D-165).
    if tenancy::is_deactivated(user).await? {
        return Ok(Some((Reason::Deactivated, tenancy::DEACTIVATED.to_owned())));
    }
    // Someone whose companies all require another way (W15.8, D-221).
    let asked = tenancy::shut_to(user, with).await?;
    Ok(asked.map(|asked| (Reason::SingleSignOn, asked)))
}

/// The password, or the account in its place, was right: on to the second
/// step.
pub(crate) async fn first_step_passed(
    session: &Session,
    user: &User,
    arrival: Option<&Arrival>,
) -> laravel::Result<Redirect> {
    session.regenerate()?;
    // Nothing from an earlier, unfinished sign-in in this browser carries
    // over to this person: not an enrolment, not a passed second step.
    forget_pending(session);
    session.put(PENDING_USER, user.id);
    session.put(PENDING_SINCE, mfa::now());
    if let Some(arrival) = arrival {
        session.put(PENDING_ARRIVAL, arrival);
    }

    if has_second_step(user).await? {
        Ok(Redirect::to("/login/mfa"))
    } else {
        Ok(Redirect::to("/mfa/setup"))
    }
}

/// A new person who just accepted an invitation and chose a password goes
/// straight on to set up their second step, as after a password step
/// (W1.4, D-145): they are not signed in until they have one.
///
/// # Errors
///
/// Returns the session's error.
pub fn continue_to_second_step(session: &Session, user_id: i64) -> laravel::Result<Redirect> {
    session.regenerate()?;
    forget_pending(session);
    session.put(PENDING_USER, user_id);
    session.put(PENDING_SINCE, mfa::now());
    Ok(Redirect::to("/mfa/setup"))
}

/// Whether the person has a second step: a passkey or an authenticator app.
/// Recovery codes only stand in for one.
pub(crate) async fn has_second_step(user: &User) -> laravel::Result<bool> {
    Ok(user.mfa_confirmed_at.is_some() || passkeys::count(user.id).await? > 0)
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

/// Count a wrong password or code (W1.3), and say whether it locked the
/// address. The lock goes to the Security log (W1.10).
pub(crate) async fn count_failure(email: &str, ip: &str) -> laravel::Result<bool> {
    if !lockout::failed(email, ip).await? {
        return Ok(false);
    }
    security::record_or_report(Event::SignInLocked {
        user: account_id(email).await?,
    })
    .await;
    Ok(true)
}

/// Whose account an address is, if anyone's: the Security log keeps the
/// person, never the address typed (D-148).
async fn account_id(email: &str) -> laravel::Result<Option<i64>> {
    Ok(User::with_email(email).await?.map(|user| user.id))
}

/// A second step was refused: logged, then counted toward the lockout.
async fn second_step_refused(user: &User, factor: Factor, ip: &str) -> laravel::Result<()> {
    security::record_or_report(Event::SecondStepRefused {
        user: user.id,
        factor,
        reason: Reason::WrongCode,
    })
    .await;
    count_failure(&user.email, ip).await?;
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
    session.forget(PASSKEY_SIGN_IN);
    session.forget(PASSKEY_SETUP);
    session.forget(PENDING_ARRIVAL);
}

/// The waiting ceremony under `key`, taken out: an answer is checked once.
fn take_ceremony<T: serde::de::DeserializeOwned>(session: &Session, key: &str) -> Option<T> {
    let sealed = session.get::<String>(key);
    session.forget(key);
    passkeys::open(&sealed?).ok()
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
    let arrival = session.get::<Arrival>(PENDING_ARRIVAL);
    let with = arrival.as_ref().map(|arrival| &arrival.with);
    forget_pending(session);
    // Asked again: a new person who just chose a password may have joined a
    // company that requires another way of signing in (W15.8).
    if let Some((reason, said)) = kept_out(user.id, with).await? {
        security::record_or_report(match with {
            Some(with) => Event::AccountRefused {
                user: Some(user.id),
                provider: with.provider,
                reason,
            },
            None => Event::PasswordRefused {
                user: Some(user.id),
                reason,
            },
        })
        .await;
        return sso::back(said);
    }
    if let Some(arrival) = &arrival
        && !single_sign_on::keep(user, arrival).await?
    {
        return sso::back(sso::UNFINISHED);
    }
    // No session starts without its row (D-148).
    security::record(Event::SignedIn { user: user.id }).await?;
    auth.login(user).await?;
    sessions::start(session);
    single_sign_on::note(session, with);
    // A password that was just checked starts the ten minutes of a re-entry
    // too (D-143); a Google or Microsoft account says nothing of it.
    if with.is_none() {
        reentry::record(session);
    }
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

/// Five tries a minute at a person's second step, at sign-in and when
/// switching company (W1.5) alike.
pub(crate) async fn throttle(user_id: i64) -> laravel::Result<(String, Limit)> {
    let limit = Limit::per_minute(5);
    let key = format!("mfa:{user_id}");
    rate_limit::check(&key, limit).await??;

    Ok((key, limit))
}

/// Whether `code` is a right, unused code from the person's authenticator
/// app; a right one is claimed, so it cannot be used again (W1.6). `stored`
/// is the person's encrypted secret.
pub(crate) async fn app_code_accepted(
    user: &User,
    stored: &str,
    code: &str,
) -> laravel::Result<bool> {
    let secret = mfa::decrypt(stored)?;
    match mfa::verify(&secret, code, user.mfa_last_step, mfa::now())? {
        Some(step) => claim_step(user.id, step).await,
        None => Ok(false),
    }
}

/// Start a passkey ceremony with the person's passkeys, sealed in the
/// session under `key`, and give the browser its options.
pub(crate) async fn start_passkey(
    session: &Session,
    user: &User,
    key: &str,
) -> laravel::Result<Json<Value>> {
    let stored = passkeys::of(user.id).await?;
    if stored.is_empty() {
        laravel::abort!(403, "There is no passkey on this account.");
    }
    let keys: Vec<_> = stored.into_iter().map(|key| key.passkey).collect();
    let (options, state) = passkeys::start_authentication(&keys)?;
    session.put(key, passkeys::seal(&state)?);

    Ok(Json(serde_json::to_value(options)?))
}

/// Whether the browser's `credential` answers the ceremony waiting under
/// `key` with one of the person's own passkeys. The ceremony is used up
/// either way.
pub(crate) async fn passkey_accepted(
    session: &Session,
    user: &User,
    key: &str,
    credential: &str,
) -> laravel::Result<bool> {
    let state: Option<PasskeyAuthentication> = take_ceremony(session, key);
    let answer = serde_json::from_str::<PublicKeyCredential>(credential).ok();
    let checked = match (state, answer) {
        (Some(state), Some(answer)) => passkeys::finish_authentication(&answer, &state).ok(),
        _ => None,
    };
    // Recorded only against the person's own passkeys.
    match checked {
        Some(result) => passkeys::record_use(user.id, &result).await,
        None => Ok(false),
    }
}

pub async fn show_challenge(session: Session) -> laravel::Result<Response> {
    let Some(user) = pending_user(&session).await? else {
        return Ok(Redirect::to("/login").into_response());
    };
    if !has_second_step(&user).await? {
        return Ok(Redirect::to("/mfa/setup").into_response());
    }

    Ok(inertia::render(
        "auth/MfaChallenge",
        props! {
            passkey => passkeys::count(user.id).await? > 0,
            app => user.mfa_confirmed_at.is_some(),
        },
    )
    .into_response())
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
        // No app: setup, which sends someone with a passkey back to it.
        return Ok(Redirect::to("/mfa/setup"));
    };

    let (key, limit) = throttle(user.id).await?;

    if !app_code_accepted(&user, stored, &form.code).await? {
        rate_limit::hit(&key, limit).await?;
        second_step_refused(&user, Factor::App, &form.request().ip().to_string()).await?;
        invalid!(code => "That code isn't valid. Check your authenticator app and try again.");
    }

    rate_limit::clear(&key).await?;
    security::record(Event::SecondStepPassed {
        user: user.id,
        factor: Factor::App,
    })
    .await?;
    second_step_passed(&auth, &verification, &session, &user).await
}

/// Options for the browser to sign in with one of the pending person's
/// passkeys. The ceremony waits, sealed, in the session.
pub async fn passkey_options(session: Session) -> laravel::Result<Json<Value>> {
    let Some(user) = pending_user(&session).await? else {
        laravel::abort!(403, "Start again with your password.");
    };
    refuse_if_locked(&session, &user).await?;
    throttle(user.id).await?;

    start_passkey(&session, &user, PASSKEY_SIGN_IN).await
}

/// The second step with a passkey (D-144). A refused passkey counts like a
/// wrong code.
pub async fn verify_passkey(
    auth: Auth<User>,
    verification: EmailVerification<User>,
    session: Session,
    form: ValidRequest<PasskeyAnswer>,
) -> laravel::Result<Redirect> {
    let Some(user) = pending_user(&session).await? else {
        return Ok(Redirect::to("/login"));
    };
    refuse_if_locked(&session, &user).await?;
    let (key, limit) = throttle(user.id).await?;

    if !passkey_accepted(&session, &user, PASSKEY_SIGN_IN, &form.credential).await? {
        rate_limit::hit(&key, limit).await?;
        second_step_refused(&user, Factor::Passkey, &form.request().ip().to_string()).await?;
        invalid!(credential => "Your passkey wasn't accepted. Try again, or use another way to sign in.");
    }

    rate_limit::clear(&key).await?;
    security::record(Event::SecondStepPassed {
        user: user.id,
        factor: Factor::Passkey,
    })
    .await?;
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
        second_step_refused(
            &user,
            Factor::RecoveryCode,
            &form.request().ip().to_string(),
        )
        .await?;
        invalid!(code => "That recovery code isn't valid, or it was used already.");
    }

    rate_limit::clear(&key).await?;
    security::record(Event::SecondStepPassed {
        user: user.id,
        factor: Factor::RecoveryCode,
    })
    .await?;
    let remaining = recovery::remaining(user.id).await?;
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
    // Someone who has a second step proves it; setting up another here
    // would let the password alone skip it.
    if has_second_step(&user).await? {
        return Ok(Redirect::to("/login/mfa").into_response());
    }

    let secret = match setup_secret(&session)? {
        Some(secret) => secret,
        None => {
            let secret = mfa::new_secret();
            session.put(SETUP_SECRET, crypt::encrypt_string(&secret)?);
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

/// The new app's secret, waiting for its first code. Encrypted, as it is once
/// it is in use (D-144): whoever reads the sessions table cannot make codes.
fn setup_secret(session: &Session) -> laravel::Result<Option<String>> {
    session
        .get::<String>(SETUP_SECRET)
        .map(|stored| crypt::decrypt_string(&stored))
        .transpose()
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
    if has_second_step(&user).await? {
        return Ok(Redirect::to("/login/mfa"));
    }
    refuse_if_locked(&session, &user).await?;
    let Some(secret) = setup_secret(&session)? else {
        return Ok(Redirect::to("/mfa/setup"));
    };

    let (key, limit) = throttle(user.id).await?;

    let Some(step) = mfa::verify(&secret, &form.code, None, mfa::now())? else {
        rate_limit::hit(&key, limit).await?;
        second_step_refused(&user, Factor::App, &form.request().ip().to_string()).await?;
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
    security::record(Event::AppSetUp { user: user.id }).await?;
    security::record(Event::SecondStepPassed {
        user: user.id,
        factor: Factor::App,
    })
    .await?;
    second_step_passed(&auth, &verification, &session, &user).await
}

/// Options for the browser to make the pending person's first passkey.
pub async fn passkey_setup_options(session: Session) -> laravel::Result<Json<Value>> {
    let Some(user) = pending_user(&session).await? else {
        laravel::abort!(403, "Start again with your password.");
    };
    if has_second_step(&user).await? {
        laravel::abort!(403, "This account already has a second step.");
    }
    refuse_if_locked(&session, &user).await?;
    throttle(user.id).await?;

    let (options, state) = passkeys::start_registration(&user, &[])?;
    session.put(PASSKEY_SETUP, passkeys::seal(&state)?);

    Ok(Json(serde_json::to_value(options)?))
}

/// The first passkey is made: it is kept, and it passes the second step.
/// A failure only counts toward the slow-down: nothing is being guessed.
pub async fn confirm_passkey_setup(
    auth: Auth<User>,
    verification: EmailVerification<User>,
    session: Session,
    form: ValidRequest<NewPasskey>,
) -> laravel::Result<Redirect> {
    let Some(user) = pending_user(&session).await? else {
        return Ok(Redirect::to("/login"));
    };
    if has_second_step(&user).await? {
        return Ok(Redirect::to("/login/mfa"));
    }
    refuse_if_locked(&session, &user).await?;
    let (key, limit) = throttle(user.id).await?;

    let state: Option<PasskeyRegistration> = take_ceremony(&session, PASSKEY_SETUP);
    let answer = serde_json::from_str::<RegisterPublicKeyCredential>(&form.credential).ok();
    let made = match (state, answer) {
        (Some(state), Some(answer)) => passkeys::finish_registration(&answer, &state).ok(),
        _ => None,
    };
    let kept = match made {
        Some(passkey) => passkeys::store(user.id, &form.name, &passkey).await?,
        None => false,
    };

    if !kept {
        rate_limit::hit(&key, limit).await?;
        invalid!(credential => "Your passkey couldn't be added. Try again, or use an authenticator app instead.");
    }

    rate_limit::clear(&key).await?;
    security::record(Event::PasskeyAdded { user: user.id }).await?;
    security::record(Event::SecondStepPassed {
        user: user.id,
        factor: Factor::Passkey,
    })
    .await?;
    second_step_passed(&auth, &verification, &session, &user).await
}

pub async fn logout(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    if let Some(user) = auth.user().await? {
        security::record_or_report(Event::SignedOut {
            user: user.id,
            reason: Reason::SignedOut,
        })
        .await;
    }
    auth.logout().await?;
    inertia.clear_history();

    Ok(Redirect::to("/"))
}
