//! The API (W15.1, D-240), under `/api/v1`. It has no session and no
//! cookies: each request carries the key of a connection, and each handler
//! starts with `connections::require`. A new route gets its part of
//! `docs/api/openapi.json` too, which tests/api.rs compares with this list.

use laravel::auth::Authenticate;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::connections::Keys;
use crate::http::handlers::api;
use crate::http::middleware::throttle_connection;

/// Where the API is; a change that breaks what is built on it gets another.
pub const PREFIX: &str = "/api/v1";

pub fn routes(route: &mut Router) {
    // For each address asking, before its key is looked up: far above what
    // the connections of one office send, so it stops only trying keys.
    let route = route.middleware(Throttle::per_minute(1_000).bucket("api-address"));
    route.group(|route| {
        route.get("/openapi.json", api::description);

        route
            .middleware(Authenticate::via::<Keys>())
            .middleware(throttle_connection)
            .group(|route| {
                route.get("/me", api::me);

                route.get("/folders", api::folders);
                route.get("/folders/{folder}/documents", api::folder_documents);
                route.get("/document-types", api::document_types);
                route.get("/link-types", api::link_types);

                route.get("/documents/{document}", api::document);
                route.get("/documents/{document}/versions/{number}/file", api::file);
                route.post("/documents/{document}/links", api::link);
                route.delete("/documents/{document}/links/{link}", api::unlink);

                route.get("/contacts", api::contacts);
                route.post("/contacts", api::add_contact);
                route.get("/contacts/{contact}", api::contact);
                route.post("/contacts/{contact}", api::change_contact);
                route.get("/contacts/{contact}/documents", api::contact_documents);
                route.get("/projects", api::projects);
                route.post("/projects", api::add_project);
                route.get("/projects/{project}", api::project);
                route.post("/projects/{project}", api::change_project);
                route.get("/projects/{project}/documents", api::project_documents);

                // A file: begun, sent to storage in parts, then checked.
                route.post("/uploads", api::start);
                route.post("/documents/{document}/uploads", api::new_version);
                route.post("/contacts/{contact}/uploads", api::for_contact);
                route.post("/projects/{project}/uploads", api::for_project);
                route.get("/uploads/{upload}", api::upload);
                route.delete("/uploads/{upload}", api::abort);
                route.post("/uploads/{upload}/parts", api::sign_parts);
                route.post("/uploads/{upload}/complete", api::complete);
            });
    });
}
