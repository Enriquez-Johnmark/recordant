//! Ends a session twelve hours after sign-in, however busy it has been, and
//! after the company's shorter idle time (W1.7, D-058, D-141). The standard
//! 60 idle minutes are the session lifetime itself. It ends one, too, that
//! signed in another way than its person's only company requires (W15.8).

use laravel::auth::{Auth, Authenticated};
use laravel::http::{Next, Request, Response, middleware};
use laravel::inertia;
use laravel::prelude::*;

use crate::http::handlers::auth;
use crate::models::User;
use crate::security::{self, Event, Reason};
use crate::{sessions, single_sign_on, tenancy};

#[middleware]
pub async fn end_long_sessions(
    Authenticated(user): Authenticated<User>,
    auth: Auth<User>,
    session: Session,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let with = single_sign_on::of(&session);
    let leaves = request.uri().path() == "/logout";
    let mut shorter = None;
    let ended = if sessions::has_ended(&session) {
        Some((sessions::ENDED.to_owned(), Reason::TwelveHours))
    } else if let Some(asked) = tenancy::shut_to(user.id, with.as_ref()).await? {
        // Their only company began to require another way of signing in, and
        // that holds for those already in too (W15.8, D-221).
        Some((asked, Reason::SingleSignOn))
    } else {
        shorter = tenancy::idle_minutes(&session, user.id).await?;
        shorter
            .filter(|&minutes| sessions::was_idle_for(&session, minutes))
            .map(|minutes| (sessions::idle_message(minutes), Reason::Idle))
    };
    if let Some((message, reason)) = ended {
        // The session ends whether or not its row is written (D-148).
        security::record_or_report(Event::SignedOut {
            user: user.id,
            reason,
        })
        .await;
        auth.logout().await?;
        inertia::flash("status", message)?;
        return Ok(redirect!(auth::show_login)
            .without_cookie(sessions::NOT_LEFT_ALONE)
            .into_response());
    }

    sessions::seen(&session);
    let response = next.run(request).await;
    Ok(if leaves {
        response.without_cookie(sessions::NOT_LEFT_ALONE)
    } else {
        response.with_cookie(sessions::in_the_browser(shorter))
    })
}
