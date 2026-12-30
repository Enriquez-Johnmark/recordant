//! Signing in with a Google or Microsoft account (W15.8, D-221): to the
//! provider and back, in place of the password step. See
//! `src/single_sign_on.rs`. The second step follows as after a password.

use laravel::auth::Authenticated;
use laravel::auth::social;
use laravel::inertia;
use laravel::prelude::*;

use crate::http::handlers::{account, auth};
use crate::models::User;
use crate::security::{self, Event, Reason};
use crate::single_sign_on::{self, Provider, Whose};
use crate::{lockout, reentry};

/// What someone is told whose sign-in did not come to its end: they went
/// back, the provider could not, or an old address was opened again.
pub const UNFINISHED: &str = "That sign-in did not finish. Try again.";

/// The provider an address names. A 404 for any other, those the framework
/// knows and we do not offer included; for one we have no client of, the
/// framework says so.
fn offered(name: &str) -> laravel::Result<Provider> {
    match Provider::from_name(name) {
        Some(provider) => Ok(provider),
        None => laravel::abort!(404),
    }
}

pub async fn redirect(Params(provider): Params<String>) -> laravel::Result<Redirect> {
    let provider = offered(&provider)?;
    // People have an account of their own beside their company's.
    social::provider(provider.named())
        .with([("prompt", "select_account")])
        .redirect()
}

/// What a provider adds to the address when it signs nobody in.
#[laravel::query]
pub struct Returned {
    error: Option<String>,
}

pub async fn callback(
    session: Session,
    Params(provider): Params<String>,
    Query(returned): Query<Returned>,
) -> laravel::Result<Redirect> {
    let provider = offered(&provider)?;
    let account = match social::user(provider.named()).await {
        Ok(account) => account,
        Err(social::Error::Denied | social::Error::InvalidState) => return back(UNFINISHED),
        // It says that it could not, or someone wrote that in the address
        // (Q6): nothing of ours is wrong. What it answers our server itself is
        // an error, such as a client secret that no longer fits.
        Err(social::Error::Provider(_)) if returned.error.is_some() => {
            return back(UNFINISHED);
        }
        Err(error) => return Err(error.into()),
    };
    let arrival = single_sign_on::arrived(provider, &account);
    let label = provider.label();

    let (user, reason, said) = match single_sign_on::whose(&arrival, account.verified_email())
        .await?
    {
        Whose::Unconfirmed => (
            None,
            Reason::UnconfirmedAddress,
            format!(
                "{label} does not confirm who has the address of this account now. Sign in with your password."
            ),
        ),
        Whose::Nobody => (
            None,
            Reason::NoAccount,
            format!(
                "There is no Recordant account with the address of this {label} account. Ask your company's administrator to invite you."
            ),
        ),
        Whose::Another(user) => (
            Some(user.id),
            Reason::AnotherAccount,
            format!(
                "You sign in to Recordant with another {label} account. Remove that one on your Account page first."
            ),
        ),
        Whose::Theirs(user) => match refused(&user, &arrival).await? {
            None => {
                security::record(Event::AccountAccepted {
                    user: user.id,
                    provider,
                })
                .await?;
                return auth::first_step_passed(&session, &user, Some(&arrival)).await;
            }
            Some((reason, said)) => (Some(user.id), reason, said),
        },
    };
    security::record_or_report(Event::AccountRefused {
        user,
        provider,
        reason,
    })
    .await;
    back(said)
}

/// Why someone whose account it is does not go on.
async fn refused(
    user: &User,
    arrival: &single_sign_on::Arrival,
) -> laravel::Result<Option<(Reason, String)>> {
    if user.is_staff {
        let said = "Our staff sign in with their password.".to_owned();
        return Ok(Some((Reason::Staff, said)));
    }
    if lockout::locked(&user.email).await? {
        return Ok(Some((Reason::Locked, lockout::LOCKED.to_owned())));
    }
    auth::kept_out(user.id, Some(&arrival.with)).await
}

/// To the sign-in page, which says why.
pub(crate) fn back(said: impl Into<String>) -> laravel::Result<Redirect> {
    inertia::flash("refused", said.into())?;
    Ok(redirect!(auth::show_login))
}

/// On the Account page: this account no longer signs the person in. Behind
/// a password re-entry, so they keep a way in.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Params(provider): Params<String>,
) -> laravel::Result<Redirect> {
    let reentered = reentry::require(&session)?;
    let Some(provider) = Provider::from_name(&provider) else {
        laravel::abort!(404);
    };
    if !single_sign_on::remove(&reentered, user.id, provider).await? {
        laravel::abort!(404);
    }
    security::record(Event::AccountRemoved {
        user: user.id,
        provider,
    })
    .await?;
    inertia::flash(
        "status",
        format!("That {} account no longer signs you in.", provider.label()),
    )?;
    Ok(redirect!(account::show))
}
