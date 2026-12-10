use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::prelude::*;

use crate::http::handlers::{auth, home, inbox, uploads};

pub fn routes(route: &mut Router) {
    route.get("/", home::show);

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", auth::show_login);
        route.post("/login", auth::login);
        route.get("/login/mfa", auth::show_challenge);
        route.post("/login/mfa", auth::verify_challenge);
        route.get("/mfa/setup", auth::show_setup);
        route.post("/mfa/setup", auth::confirm_setup);
    });

    route.middleware(Authenticate).group(|route| {
        route.get("/inbox", inbox::show);
        route.post("/inbox/{document}/file", inbox::file);
        route.post("/logout", auth::logout);

        route.post("/uploads", uploads::start);
        route.get("/uploads/{upload}", uploads::status);
        route.post("/uploads/{upload}/parts", uploads::sign_parts);
        route.post("/uploads/{upload}/complete", uploads::complete);
        route.delete("/uploads/{upload}", uploads::abort);
    });
}
