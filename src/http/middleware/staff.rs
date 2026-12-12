//! Only our staff reach the staff console (W1.1, D-139). To anyone else it
//! does not exist: 404, so a company user learns nothing about it. The
//! refusal goes to the Security log (W1.10, D-148).

use laravel::auth::Authenticated;
use laravel::http::{Next, Request, Response, middleware};

use crate::models::User;
use crate::security::{self, Event, Reason};

#[middleware]
pub async fn require_staff(
    Authenticated(user): Authenticated<User>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    if !user.is_staff {
        security::record_or_report(Event::AccessRefused {
            user: user.id,
            company: None,
            reason: Reason::NotStaff,
        })
        .await;
        laravel::abort!(404);
    }
    Ok(next.run(request).await)
}
