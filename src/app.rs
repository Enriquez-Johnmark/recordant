use laravel::Application;
use laravel::foundation::ApplicationBuilder;
use laravel::inertia;
use laravel::model;
use laravel::validation::PasswordRule;

use crate::http::middleware::HandleInertiaRequests;
use crate::models::User;
use crate::{passwords, routes};

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_services(|app| {
            // The length every `password` rule checks (W1.3, D-138);
            // `passwords::GoodPassword` adds the rest.
            app.instance(PasswordRule::min(passwords::MIN_LENGTH).max(passwords::MAX_LENGTH));
        })
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing.web(routes::web::routes);
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
            });
        })
}
