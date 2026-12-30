//! Tells the two root views the language of the page (W15.9, D-253).

use laravel::http::{Next, Request, Response, middleware};

use crate::language::Language;

#[middleware]
pub async fn tell_language(request: Request, next: Next) -> Response {
    laravel::view::share("language", Language::of(&request).code());
    next.run(request).await
}
