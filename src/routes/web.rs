use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::http::handlers::{auth, home, inbox, passwords, uploads};

pub fn routes(route: &mut Router) {
    route.get("/", home::show);

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", auth::show_login);
        route.post("/login", auth::login);
        route.get("/login/mfa", auth::show_challenge);
        route.post("/login/mfa", auth::verify_challenge);
        route.get("/mfa/setup", auth::show_setup);
        route.post("/mfa/setup", auth::confirm_setup);

        // Password reset (W1.3). Each address gets one link a minute from the
        // framework; these throttles stop one client trying many addresses
        // or tokens.
        route.get("/forgot-password", passwords::show_forgot_password);
        route
            .post("/forgot-password", passwords::send_reset_link)
            .middleware(Throttle::per_minute(5).bucket("password-reset-link"));
        route.get("/reset-password/{token}", passwords::show_reset_password);
        route
            .post("/reset-password", passwords::reset_password)
            .middleware(Throttle::per_minute(10).bucket("password-reset"));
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
