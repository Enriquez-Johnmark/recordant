//! The Scan page (W15.5, D-252): papers photographed with a phone, also
//! without a connection. The phone keeps this page and opens it by itself,
//! so what we send here names nobody and no company: whom it is for the page
//! asks once there is a connection, with `whose`.

use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::view::View;
use serde::Serialize;

use crate::abilities::{self, Ability};
use crate::models::User;
use crate::tenancy;

/// The page alone, the same for everyone.
pub async fn show() -> View {
    view("scan", ())
}

/// Whose scans the phone may show and send now, and to which company.
#[derive(Serialize)]
pub struct Whose {
    user: i64,
    company: Ulid,
    company_name: String,
}

pub async fn whose(user: Authenticated<User>, session: Session) -> laravel::Result<Json<Whose>> {
    let company = abilities::require(&session, user.id, Ability::Use)
        .await?
        .company;
    let Some((working, _)) = tenancy::working(&session, user.id).await? else {
        laravel::abort!(404)
    };
    Ok(Json(Whose {
        user: user.id,
        company,
        company_name: working.name,
    }))
}
