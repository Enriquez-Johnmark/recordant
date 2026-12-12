//! Password reset by an emailed link (W1.3).
//!
//! The framework makes the token: it is emailed, works once and expires
//! after 60 minutes, and a reset signs the person out everywhere. A reset
//! does not sign in: the person signs in again with the new password and
//! their second factor. Every answer reads the same whether or not the
//! address has an account.

use laravel::auth::Passwords;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::http::handlers::auth;
use crate::lockout;
use crate::models::User;
use crate::passwords::GoodPassword;
use crate::security::{self, Event};

/// Shown after every request for a link, whether or not anyone has that address.
pub const LINK_SENT: &str = "If that address has an account, we've emailed it a link to reset the password. The link works once, for 60 minutes.";

#[laravel::input]
#[validate(anyone)]
pub struct ForgotPassword {
    #[transform(lowercase)]
    #[validate(required, email)]
    email: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct ResetPassword {
    #[validate(required)]
    token: String,
    #[transform(lowercase)]
    #[validate(required, email)]
    email: String,
    #[validate(bail, required, password, confirmed, GoodPassword)]
    password: Password,
}

#[laravel::query]
pub struct ResetLink {
    #[default]
    email: String,
}

pub async fn show_forgot_password() -> Page {
    inertia::render("auth/ForgotPassword", ())
}

pub async fn send_reset_link(
    passwords: Passwords<User>,
    Valid(form): Valid<ForgotPassword>,
) -> laravel::Result<Redirect> {
    passwords.send_reset_link(&form.email).await?;
    // The answer is the same for every address, logged or not; the row
    // names the person, never the address typed (D-148).
    security::record_or_report(Event::PasswordResetRequested {
        user: User::with_email(&form.email).await?.map(|user| user.id),
    })
    .await;
    inertia::flash("status", LINK_SENT)?;

    Ok(Redirect::back())
}

#[laravel::auth::page(reset_password)]
pub async fn show_reset_password(
    passwords: Passwords<User>,
    Params(token): Params<String>,
    Query(ResetLink { email }): Query<ResetLink>,
) -> laravel::Result<Page> {
    // Checked without using it up, so an old link says so before the person
    // types a new password.
    let usable = passwords.validate(&email, &token).await?.is_some();

    Ok(inertia::render(
        "auth/ResetPassword",
        props! { token => token, email => email, usable => usable },
    ))
}

pub async fn reset_password(
    passwords: Passwords<User>,
    Valid(form): Valid<ResetPassword>,
) -> laravel::Result<Redirect> {
    passwords
        .reset(&form.email, &form.token, &form.password)
        .await?;
    // Whoever holds the mailbox may sign in again at once (W1.3).
    lockout::unlock(&form.email).await?;
    if let Some(user) = User::with_email(&form.email).await? {
        security::record(Event::PasswordReset { user: user.id }).await?;
    }
    inertia::flash(
        "status",
        "Your password has been changed. Sign in with the new one.",
    )?;

    Ok(redirect!(auth::show_login))
}
