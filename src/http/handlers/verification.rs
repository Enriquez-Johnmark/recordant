//! Email verification before first use (W1.3).
//!
//! A person who has not opened the link in their verification email can
//! sign in, but every company page sends them to the notice page instead
//! (`RequireVerifiedEmail` in `src/routes/web.rs`). The first link goes out
//! when they sign in; the notice page can send another. The framework signs
//! each link, binds it to the person and their current address, and lets it
//! work for 60 minutes.

use laravel::auth::{EmailVerification, InvalidVerificationLink, MustVerifyEmail};
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::url::InvalidSignature;

use crate::http::handlers::inbox;
use crate::models::User;

#[laravel::auth::page(verification_notice)]
pub async fn notice(user: Authenticated<User>) -> Response {
    if user.has_verified_email() {
        return Redirect::intended(inbox::show, ()).into_response();
    }

    inertia::render("auth/VerifyEmail", props! { email => &user.email }).into_response()
}

pub async fn resend(
    user: Authenticated<User>,
    verification: EmailVerification<User>,
) -> laravel::Result<Redirect> {
    if user.has_verified_email() {
        return Ok(Redirect::intended(inbox::show, ()));
    }

    verification.send_link(&user).await?;
    inertia::flash("status", "We've emailed you a new link.")?;

    Ok(Redirect::back())
}

#[laravel::auth::page(verify_email)]
pub async fn verify(verification: EmailVerification<User>) -> laravel::Result<Redirect> {
    if let Err(error) = verification.verify().await {
        if error.is::<InvalidSignature>() || error.is::<InvalidVerificationLink>() {
            inertia::flash(
                "status",
                "That link has expired or is not yours. Ask for a new one below.",
            )?;
            return Ok(redirect!(notice));
        }

        return Err(error);
    }

    inertia::flash("status", "Thank you, your email address is verified.")?;
    Ok(Redirect::intended(inbox::show, ()))
}
