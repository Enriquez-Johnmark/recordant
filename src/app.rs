use laravel::Application;
use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::HandleCors;
use laravel::inertia;
use laravel::model;
use laravel::validation::PasswordRule;

use crate::http::middleware::{
    HandleInertiaRequests, remember_origin, remember_session, safe_headers, tell_language,
    without_nul,
};
use crate::models::User;
use crate::production::Proxies;
use crate::session_store::Sessions;
use crate::{passwords, routes};

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_services(|app| {
            // In place of the framework's own, which lets requests that
            // overlap undo each other's session (D-251).
            app.sessions()
                .extend("database", |_| async { Ok(Sessions) });
            // The length every `password` rule checks (W1.3, D-138);
            // `passwords::GoodPassword` adds the rest.
            app.instance(PasswordRule::min(passwords::MIN_LENGTH).max(passwords::MAX_LENGTH));
        })
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                // For other software (W15.1).
                .api(routes::api::routes)
                .api_prefix(routes::api::PREFIX)
                .routes(routes::monitoring::routes)
                // The load balancer asks each server by its address, a name
                // the app answers for nothing else (W7.7, D-209).
                .health("/up");
        })
        .with_errors(|errors, _| {
            // What someone searches for is kept nowhere, also when the form
            // it came in is refused (D-067, D-204).
            errors.dont_flash(["text"]);
        })
        .with_middleware(|middleware, config| {
            // The balancer's word for who is asking, and no one else's (Q6,
            // D-177).
            middleware.trust_proxies(config.section::<Proxies>().addresses.iter());
            // Before the framework trims text and empties blanks (Q4, D-167).
            middleware.prepend(without_nul);
            // Every answer, error pages and files included (Q6, D-170).
            middleware.append(safe_headers);
            // No page on another site calls us: the API is for software,
            // which keeps its key where no browser reads it (W15.1, D-240).
            middleware.remove::<HandleCors>();
            middleware.api(|api| {
                api.prepend(remember_origin);
            });
            middleware.web(|web| {
                // First, so every Security log row written later in the
                // request knows where it came from (W1.10, D-148).
                web.prepend(remember_origin);
                // Before anything changes the session (D-251).
                web.append(remember_session);
                web.append(tell_language);
                web.append(inertia::middleware(HandleInertiaRequests));
            });
        })
}
