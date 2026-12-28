//! Old tabs (W1.5, D-146). Every page sends back the id of the company it was
//! drawn for, in the `X-Recordant-Company` header. A request from a page of
//! another company, such as a tab left open before switching in another tab,
//! is refused before its handler runs, so it never acts in the wrong company:
//!
//! - a page visit or form (Inertia) reloads into the current company's Inbox
//!   with "You switched to … in another tab";
//! - an upload or other request from the page gets a 409 that says to reload.
//!
//! A request without the header (a typed address or a bookmark) opens in the
//! current company. Someone working in a company that has since been
//! suspended, or that has deactivated them (W7.1), is first moved to their
//! next active company, and the request is refused the same way, with a
//! message that says so.

use laravel::auth::Authenticated;
use laravel::http::{Method, Next, Request, Response, middleware};
use laravel::inertia;
use laravel::prelude::*;
use laravel::str::Ulid;
use serde_json::json;

use crate::models::User;
use crate::security::{self, Event, Reason};
use crate::tenancy::{self, Moved};

/// The header that names the company a page was drawn for.
pub const HEADER: &str = "x-recordant-company";

#[middleware]
pub async fn refuse_other_companies_tabs(
    Authenticated(user): Authenticated<User>,
    session: Session,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    // Signing out works from any tab.
    if request.uri().path() == "/logout" {
        return Ok(next.run(request).await);
    }

    let sent = request.header(HEADER).map(str::to_owned);
    // Working out the company also keeps it in the session, so a company the
    // person joins on this request never takes its place without a switch.
    let message = match tenancy::move_off_unavailable(&session, user.id).await? {
        Some(Moved {
            suspended,
            deactivated,
            asks,
            to,
        }) => Some(match (deactivated, suspended) {
            // Its own sentence, with what to do about it.
            (None, None) if let Some(asked) = asks => {
                format!("{asked} You're now in {}.", to.name)
            }
            (Some(old), _) => format!(
                "Your access to {old} has been turned off; you're now in {}.",
                to.name
            ),
            (None, Some(old)) => format!("{old} is suspended; you're now in {}.", to.name),
            (None, None) => format!("You're now in {}.", to.name),
        }),
        None => match (sent, tenancy::working(&session, user.id).await?) {
            (Some(sent), Some((current, _))) if sent.parse::<Ulid>().ok() != Some(current.id) => {
                // Refused, and logged (W1.10, D-148). The row names the
                // company being worked in, never the header's text.
                security::record_or_report(Event::AccessRefused {
                    user: user.id,
                    company: Some(current.id),
                    reason: Reason::OtherCompanyTab,
                })
                .await;
                Some(format!("You switched to {} in another tab.", current.name))
            }
            _ => None,
        },
    };
    let Some(message) = message else {
        return Ok(next.run(request).await);
    };

    // Our staff see no Inbox where they were let in (W9.1).
    let start = if user.is_staff { "/folders" } else { "/inbox" };
    if request.header("x-inertia").is_some() {
        inertia::flash("toast", &message)?;
        return Ok(inertia::location(start)?.into_response());
    }
    if *request.method() == Method::GET && !request.wants_json() {
        inertia::flash("toast", &message)?;
        return Ok(Redirect::to(start).into_response());
    }
    Ok((
        StatusCode::CONFLICT,
        Json(json!({ "message": format!("{message} Reload the page to continue.") })),
    )
        .into_response())
}
