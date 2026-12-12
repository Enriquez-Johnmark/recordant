//! Keeps where each request came from, its IP address and device, for the
//! Security log's rows written while it runs (W1.10, D-148). Kept hidden in
//! the request's context, so log lines do not carry the IP address.

use laravel::http::{Next, Request, Response, middleware};

use crate::activity::Origin;
use crate::security;

#[middleware]
pub async fn remember_origin(request: Request, next: Next) -> Response {
    security::remember(&Origin::of(&request));
    next.run(request).await
}
