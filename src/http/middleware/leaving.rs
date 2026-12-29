//! A company that is leaving can read and download, and change nothing
//! (W7.3, D-200). The database refuses changes as well; this answers before
//! it with words. The People page still works, so that someone who should no
//! longer get in can be kept out, and so do the switch to another company and
//! a search, in Trash too, which is sent as a form but changes nothing.

use laravel::auth::Authenticated;
use laravel::http::{Method, Next, Request, Response, middleware};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use crate::models::User;
use crate::{leaving, tenancy};

/// What may still be sent, by how its address starts.
const STILL_WORKS: [&str; 6] = [
    "/people/",
    "/companies/",
    "/activity/export",
    "/reports/export",
    "/company-export",
    "/search",
];

#[middleware]
pub async fn read_only_while_leaving(
    Authenticated(user): Authenticated<User>,
    session: Session,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let path = request.uri().path();
    // The page's own address alone: what comes after it restores and deletes.
    let reads = path == "/trash" && request.method() == Method::POST;
    // A connection can be ended, and told no more.
    let ends = path.starts_with("/connections/") && request.method() == Method::DELETE;
    if request.method().is_safe()
        || reads
        || ends
        || STILL_WORKS.iter().any(|start| path.starts_with(start))
    {
        return Ok(next.run(request).await);
    }
    let Some((company, _)) = tenancy::working(&session, user.id).await? else {
        return Ok(next.run(request).await);
    };
    let ended =
        tenancy::within(company.id, async |tx| leaving::since(tx, company.id).await).await?;
    if ended.is_none() {
        return Ok(next.run(request).await);
    }
    let message = leaving::read_only();
    if request.header("x-inertia").is_some() {
        // An error, so that what was typed stays; the layout of every page
        // of a company shows it.
        invalid!(leaving => message);
    }
    Ok((StatusCode::FORBIDDEN, Json(json!({ "message": message }))).into_response())
}
