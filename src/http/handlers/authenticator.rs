//! Replacing the authenticator app from the Account page (W1.6, D-144).
//!
//! A replacement starts after a password re-entry: a new secret is kept,
//! encrypted, in the session, and the page shows its QR code in place. A code
//! from the new app finishes it; until then the old app keeps working.

use laravel::auth::Authenticated;
use laravel::crypt;
use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};
use serde::Serialize;

use crate::http::handlers::account;
use crate::models::User;
use crate::{mfa, reentry};

const NEW_SECRET: &str = "account.new_authenticator";

#[laravel::input]
#[validate(authenticated)]
pub struct Code {
    #[validate(required, max_length(16))]
    code: String,
}

/// The replacement waiting for a code, as the page's `new_app` prop.
#[derive(Serialize)]
pub(crate) struct NewApp {
    qr: String,
    secret: String,
}

pub(crate) fn pending(session: &Session, user: &User) -> laravel::Result<Option<NewApp>> {
    let Some(secret) = new_secret(session)? else {
        return Ok(None);
    };

    Ok(Some(NewApp {
        qr: mfa::qr_data_url(&secret, &user.email)?,
        secret,
    }))
}

fn new_secret(session: &Session) -> laravel::Result<Option<String>> {
    session
        .get::<String>(NEW_SECRET)
        .map(|stored| crypt::decrypt_string(&stored))
        .transpose()
}

pub async fn start(
    Authenticated(_user): Authenticated<User>,
    session: Session,
) -> laravel::Result<Redirect> {
    reentry::require(&session)?;

    session.put(NEW_SECRET, crypt::encrypt_string(&mfa::new_secret())?);
    Ok(redirect!(account::show))
}

pub async fn confirm(
    Authenticated(user): Authenticated<User>,
    session: Session,
    form: ValidRequest<Code>,
) -> laravel::Result<Redirect> {
    let reentered = reentry::require(&session)?;
    let Some(secret) = new_secret(&session)? else {
        return Ok(redirect!(account::show));
    };

    let Some(step) = mfa::verify(&secret, &form.code, None, mfa::now())? else {
        invalid!(code => "That code isn't valid. Check the code in your new authenticator app and try again.");
    };

    User::replace_authenticator(&reentered, user.id, &mfa::encrypt(&secret)?, step).await?;
    session.forget(NEW_SECRET);
    tracing::info!(
        target: "recordant::security",
        user_id = user.id,
        "authenticator app replaced"
    );

    inertia::flash(
        "status",
        "Your authenticator app has been replaced. Codes from the old one no longer work.",
    )?;
    Ok(redirect!(account::show))
}

pub async fn cancel(session: Session) -> Redirect {
    session.forget(NEW_SECRET);
    redirect!(account::show)
}
