use laravel::prelude::*;

use crate::http::handlers::home;

pub fn routes(route: &mut Router) {
    route.get("/", home::show);
}
