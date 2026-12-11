//! Password re-entry (W1.9, D-143): the re-entry dialog sends the person's
//! password here before a dangerous action is sent again. A right password
//! starts ten minutes in which dangerous actions are allowed.

use laravel::auth::{Auth, Authenticated};
use laravel::hash::Password;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use crate::models::User;
use crate::reentry::{self, Check};

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmPassword {
    #[validate(required)]
    current_password: Password,
}

pub async fn confirm(
    auth: Auth<User>,
    Authenticated(user): Authenticated<User>,
    session: Session,
    form: ValidRequest<ConfirmPassword>,
) -> laravel::Result<Redirect> {
    let ip = form.request().ip().to_string();
    match reentry::check(&auth, &session, &user, &ip, &form.current_password).await? {
        Check::Passed(_) => Ok(Redirect::back()),
        Check::Locked => reentry::sign_out_locked(&auth).await,
    }
}
