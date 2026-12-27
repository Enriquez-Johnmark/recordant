//! What an outside monitor asks (W7.6, D-208): no session, no cookie and no
//! page.

use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::http::handlers::health;

pub fn routes(route: &mut Router) {
    route
        .get("/health", health::show)
        .middleware(Throttle::per_minute(30).bucket("health"));
}
