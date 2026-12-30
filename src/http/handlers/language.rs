//! Choosing the language of the pages (W15.9, D-253), signed in or not.

use laravel::prelude::*;

use crate::language::{self, Language};

#[laravel::input]
#[validate(anyone)]
pub struct Choice {
    #[validate(required)]
    language: Language,
}

/// The page opens itself again after this: its words are there from the start.
pub async fn update(Valid(form): Valid<Choice>) -> laravel::Result<Redirect> {
    if !language::filipino_is_offered() {
        laravel::abort!(404);
    }
    Ok(Redirect::back().with_cookie(form.language.remembered()))
}
