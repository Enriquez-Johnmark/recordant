//! How often a connection may ask (W15.1, D-240), counted for each on its
//! own, so that one that runs away stops neither the others nor the app.

use laravel::http::middleware::Throttle;
use laravel::http::{Next, Request, Response, middleware};

use crate::connections;

/// Requests a minute.
pub const A_MINUTE: u32 = 120;

#[middleware]
pub async fn throttle_connection(request: Request, next: Next) -> laravel::Result<Response> {
    let throttle = Throttle::per_minute(A_MINUTE).bucket("api");
    match connections::id() {
        Some(id) => throttle.by(id.to_string()).handle(request, next).await,
        // Not through the guard: nothing below answers it.
        None => throttle.handle(request, next).await,
    }
}
