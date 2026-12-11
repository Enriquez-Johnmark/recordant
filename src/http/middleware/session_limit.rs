//! Ends a session twelve hours after sign-in, however busy it has been, and
//! after the company's shorter idle time (W1.7, D-058, D-141). The standard
//! 60 idle minutes are the session lifetime itself.

use laravel::auth::{Auth, Authenticated};
use laravel::http::{Next, Request, Response, middleware};
use laravel::inertia;
use laravel::prelude::*;

use crate::http::handlers::auth;
use crate::models::User;
use crate::{sessions, tenancy};

#[middleware]
pub async fn end_long_sessions(
    Authenticated(user): Authenticated<User>,
    auth: Auth<User>,
    session: Session,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let ended = if sessions::has_ended(&session) {
        Some(sessions::ENDED.to_owned())
    } else {
        tenancy::idle_minutes(&session, user.id)
            .await?
            .filter(|&minutes| sessions::was_idle_for(&session, minutes))
            .map(sessions::idle_message)
    };
    if let Some(message) = ended {
        auth.logout().await?;
        inertia::flash("status", message)?;
        return Ok(redirect!(auth::show_login).into_response());
    }

    sessions::seen(&session);
    Ok(next.run(request).await)
}
