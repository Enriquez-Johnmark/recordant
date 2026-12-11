//! Only our staff reach the staff console (W1.1, D-139). To anyone else it
//! does not exist: 404, so a company user learns nothing about it.

use laravel::auth::Authenticated;
use laravel::http::{Next, Request, Response, middleware};

use crate::models::User;

#[middleware]
pub async fn require_staff(
    Authenticated(user): Authenticated<User>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    if !user.is_staff {
        laravel::abort!(404);
    }
    Ok(next.run(request).await)
}
