//! A company that is leaving can read and download, and change nothing
//! (W7.3, D-200). The database refuses changes as well; this answers before
//! it with words. The People page still works, so that someone who should no
//! longer get in can be kept out, and so do the switch to another company and
//! a search, which is sent as a form but changes nothing.

use laravel::auth::Authenticated;
use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use crate::models::User;
use crate::{leaving, tenancy};

/// What may still be sent, by how its address starts.
const STILL_WORKS: [&str; 4] = ["/people/", "/companies/", "/activity/export", "/search"];

#[middleware]
pub async fn read_only_while_leaving(
    Authenticated(user): Authenticated<User>,
    session: Session,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let path = request.uri().path();
    if request.method().is_safe() || STILL_WORKS.iter().any(|start| path.starts_with(start)) {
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
