//! Keeps requests that overlap from undoing each other's session (D-251): what
//! was read is remembered, so that `session_store` writes only what this
//! request changed.

use laravel::http::{Next, Request, Response, middleware};
use laravel::prelude::Session;

use crate::session_store::READ;

/// Sent by a page that asks again and again (`resources/js/lib/asking.ts`).
const ASKING: &str = "x-asking";

/// What one page leaves for the next: the message to show, and errors.
const FOR_THE_NEXT_PAGE: &str = "inertia";

#[middleware]
pub async fn remember_session(session: Session, request: Request, next: Next) -> Response {
    if is_beside_the_page(&request) {
        // It opens no page, so the message is not for it. Taken out before
        // the rest is remembered, it is as if nobody had touched it.
        session.forget(FOR_THE_NEXT_PAGE);
    }
    // Only our own store takes it out again; tests may keep sessions elsewhere.
    session.forget(READ);
    session.put(READ, session.all());
    next.run(request).await
}

/// Whether `request` is made by a page that stays open: for a picture, a part
/// of an upload, or to see what is new.
fn is_beside_the_page(request: &Request) -> bool {
    let says = |name: &str| {
        request
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
    };
    if says("x-inertia").is_some() {
        return says(ASKING).is_some();
    }
    says("sec-fetch-dest").is_some_and(|what| what != "document")
}
