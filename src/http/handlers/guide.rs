//! The guide for the people who use Recordant (W8.8, D-260). It is the same
//! for everyone and reads nothing of any company, so it asks for no sign-in.

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::guide;

pub async fn index() -> Page {
    inertia::render("guide/Index", props! { contents => guide::contents() })
}

pub async fn show(Params((part, page)): Params<(String, String)>) -> laravel::Result<Page> {
    let Some(found) = guide::page(&part, &page) else {
        laravel::abort!(404);
    };
    let text = found.text;
    Ok(inertia::render(
        "guide/Show",
        props! { contents => guide::contents(), part, page, text },
    ))
}
