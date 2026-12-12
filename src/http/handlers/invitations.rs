//! An invitation link (W1.4, D-145). The page names the company, the
//! inviter and the role, then offers what fits:
//!
//! - a new person checks their name and chooses a password, and goes on to
//!   set up two-step sign-in without typing the password again;
//! - someone with an account signs in (password and second step), comes back
//!   here and joins;
//! - a staff address, or a link that no longer works, is explained and
//!   nothing else happens.
//!
//! Only the holder of the link learns whether its address has an account;
//! the admin who sent it never does.

use laravel::auth::{Auth, Authenticated};
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::http::handlers::auth;
use crate::invitations::{self, Joining};
use crate::models::User;
use crate::passwords::GoodPassword;
use crate::tenancy;

#[laravel::input]
#[validate(anyone)]
pub struct Acceptance {
    #[validate(required, max_length(255))]
    name: String,
    #[validate(bail, required, password, confirmed, GoodPassword)]
    password: Password,
}

/// What the page offers, by the visitor and the address.
fn page(opened: Option<&invitations::Opened>, offer: &str, signed_in_as: Option<&str>) -> Page {
    inertia::render(
        "invitations/Show",
        props! {
            invitation => opened,
            offer => offer,
            signed_in_as => signed_in_as,
            gone => invitations::GONE,
        },
    )
}

pub async fn show(auth: Auth<User>, Params(token): Params<String>) -> laravel::Result<Page> {
    let Some(opened) = invitations::open(&token).await? else {
        return Ok(page(None, "gone", None));
    };
    let offer = match auth.user().await? {
        Some(user) => {
            if user.is_staff {
                "staff"
            } else if user.email != opened.email {
                return Ok(page(Some(&opened), "other_account", Some(&user.email)));
            } else {
                "join"
            }
        }
        None => match User::with_email(&opened.email).await? {
            Some(account) => {
                if account.is_staff {
                    "staff"
                } else {
                    "sign_in"
                }
            }
            None => "new",
        },
    };
    Ok(page(Some(&opened), offer, None))
}

/// A new person accepts: their account is made, they join, and they go on
/// to set up their second step.
pub async fn accept(
    auth: Auth<User>,
    session: Session,
    Params(token): Params<String>,
    Valid(form): Valid<Acceptance>,
) -> laravel::Result<Redirect> {
    let back = Redirect::to(format!("/invitations/{token}"));
    if auth.check().await? {
        return Ok(back);
    }
    let Some(user_id) =
        invitations::accept_as_new_person(&token, form.name.trim(), &form.password).await?
    else {
        // The link stopped working, or the address has an account by now:
        // the page says which.
        return Ok(back);
    };
    inertia::flash(
        "status",
        "Your account is ready. Now add a second step for signing in.",
    )?;
    auth::continue_to_second_step(&session, user_id)
}

/// "Sign in to join" leads here: a guest is sent to sign in and brought back
/// (the framework remembers this page), then sees the link's page.
pub async fn sign_in_to_join(
    _user: Authenticated<User>,
    Params(token): Params<String>,
) -> Redirect {
    Redirect::to(format!("/invitations/{token}"))
}

/// Someone signed in joins with a link for their own address.
pub async fn join(
    user: Authenticated<User>,
    Params(token): Params<String>,
) -> laravel::Result<Redirect> {
    let opened = invitations::open(&token).await?;
    match invitations::join(&token, &user).await? {
        Joining::Joined => {
            let Some(opened) = opened else {
                return Ok(Redirect::to("/inbox"));
            };
            // Someone already working in another company confirms it's them
            // before working in the new one, as for any switch, or stays
            // where they are (W1.5, D-146).
            if tenancy::companies_of(user.id).await?.len() > 1 {
                inertia::flash(
                    "status",
                    format!(
                        "You've joined {}. Confirm it's you to start working there.",
                        opened.company
                    ),
                )?;
                return Ok(Redirect::to(format!(
                    "/companies/{}/switch",
                    opened.company_id
                )));
            }
            // The Inbox shows its messages as a toast.
            inertia::flash("toast", format!("You've joined {}.", opened.company))?;
            Ok(Redirect::to("/inbox"))
        }
        Joining::AlreadyMember => {
            inertia::flash("toast", "You're already a member of this company.")?;
            Ok(Redirect::to("/inbox"))
        }
        Joining::Gone | Joining::NotForYou | Joining::Staff => {
            Ok(Redirect::to(format!("/invitations/{token}")))
        }
    }
}
