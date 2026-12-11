//! Ends a session twelve hours after sign-in, however busy it has been
//! (W1.7, D-058). The idle limit is the session lifetime itself.

use laravel::auth::Auth;
use laravel::http::{Next, Request, Response, middleware};
use laravel::inertia;
use laravel::prelude::*;

use crate::http::handlers::auth;
use crate::models::User;
use crate::sessions;

#[middleware]
pub async fn end_long_sessions(
    auth: Auth<User>,
    session: Session,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    if auth.check().await? && sessions::has_ended(&session) {
        auth.logout().await?;
        inertia::flash("status", sessions::ENDED)?;
        return Ok(redirect!(auth::show_login).into_response());
    }
    Ok(next.run(request).await)
}
