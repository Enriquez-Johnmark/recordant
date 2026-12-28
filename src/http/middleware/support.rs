//! Our staff on a company's pages (W9.1, D-234). Without support access every
//! one is a 404. With it, only the pages `support::opens` names are there;
//! each is written in the company's Activity log before it is made, and
//! nothing can be changed: not here, and not in the database either.

use laravel::auth::Authenticated;
use laravel::http::{Method, Next, Request, Response, middleware};
use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use crate::models::User;
use crate::security::{self, Event, Reason};
use crate::{support, tenancy};

/// Where our staff find what they asked for.
pub const PAGE: &str = "/console/support";

const OVER: &str = "Your access to that company is over.";

#[middleware]
pub async fn as_support(
    Authenticated(user): Authenticated<User>,
    session: Session,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    if !user.is_staff {
        return Ok(next.run(request).await);
    }
    let method = request.method().clone();
    let inertia = request.header("x-inertia").is_some();
    let Some(visit) = support::visit(&session, user.id).await? else {
        let refused = Event::AccessRefused {
            user: user.id,
            company: None,
            reason: Reason::NotLetIn,
        };
        security::record_or_report(refused).await;
        // It ended while they were looking: say so once.
        if support::leave(&session) {
            inertia::flash("status", OVER)?;
            if inertia {
                return Ok(inertia::location(PAGE)?.into_response());
            }
            if method == Method::GET && !request.wants_json() {
                return Ok(Redirect::to(PAGE).into_response());
            }
        }
        laravel::abort!(404);
    };
    let company = visit.company.id;
    let Some(opened) = support::opens(&method, request.uri().path()) else {
        let changes = !method.is_safe();
        security::record_or_report(Event::AccessRefused {
            user: user.id,
            company: Some(company),
            reason: if changes {
                Reason::ReadOnly
            } else {
                Reason::NotLetIn
            },
        })
        .await;
        if !changes {
            laravel::abort!(404);
        }
        if inertia {
            // The layout of every page of a company shows it.
            invalid!(leaving => support::READ_ONLY);
        }
        let message = json!({ "message": support::READ_ONLY });
        return Ok((StatusCode::FORBIDDEN, Json(message)).into_response());
    };
    support::log_page(company, user.id, opened).await?;
    Ok(tenancy::reading(next.run(request)).await)
}
