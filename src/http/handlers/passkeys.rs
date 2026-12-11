//! Passkeys on the Account page (W1.6, D-144): add one, or remove one, each
//! behind a password re-entry (D-143). The last way in cannot be removed.
//!
//! Adding takes two requests, as at sign-in: options for the browser, then
//! its answer. The ceremony waits, sealed, in the session.

use laravel::auth::Authenticated;
use laravel::inertia;
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::{ValidRequest, invalid};
use serde_json::Value;
use webauthn_rs::prelude::{PasskeyRegistration, RegisterPublicKeyCredential};

use crate::http::handlers::account;
use crate::models::User;
use crate::passkeys::{self, Removal};
use crate::reentry;

const NEW_PASSKEY: &str = "account.new_passkey";

/// What the page says when the last way in would go.
pub const LAST_WAY_IN: &str = "This is your only way to finish signing in. Add a passkey or an authenticator app before you remove it.";

#[laravel::input]
#[validate(authenticated)]
pub struct NewPasskey {
    #[validate(required, max_length(60))]
    name: String,
    #[validate(required, max_length(16384))]
    credential: String,
}

/// Options for the browser to make another passkey. Passkeys the person
/// already has are listed, so a device is not asked for a second one.
pub async fn options(
    Authenticated(user): Authenticated<User>,
    session: Session,
) -> laravel::Result<Json<Value>> {
    reentry::require(&session)?;

    let existing: Vec<_> = passkeys::of(user.id)
        .await?
        .into_iter()
        .map(|stored| stored.passkey)
        .collect();
    let (options, state) = passkeys::start_registration(&user, &existing)?;
    session.put(NEW_PASSKEY, passkeys::seal(&state)?);

    Ok(Json(serde_json::to_value(options)?))
}

/// Keep the browser's new passkey under the name the person gave.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    form: ValidRequest<NewPasskey>,
) -> laravel::Result<Redirect> {
    reentry::require(&session)?;

    // An answer is checked once.
    let sealed = session.get::<String>(NEW_PASSKEY);
    session.forget(NEW_PASSKEY);
    let state = sealed.and_then(|sealed| passkeys::open::<PasskeyRegistration>(&sealed).ok());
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
        invalid!(credential => "Your passkey couldn't be added. Try again.");
    }

    tracing::info!(target: "recordant::security", user_id = user.id, "passkey added");
    inertia::flash("status", "Your passkey was added.")?;
    Ok(redirect!(account::show))
}

/// Remove one of the person's passkeys. Someone else's is a 404, like one
/// that does not exist.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let reentered = reentry::require(&session)?;

    match passkeys::remove(&reentered, &user, id).await? {
        Removal::Removed => {}
        Removal::LastWayIn => invalid!(passkey => LAST_WAY_IN),
        Removal::NotFound => laravel::abort!(404),
    }

    tracing::info!(target: "recordant::security", user_id = user.id, "passkey removed");
    inertia::flash(
        "status",
        "The passkey was removed. It no longer signs you in.",
    )?;
    Ok(redirect!(account::show))
}
