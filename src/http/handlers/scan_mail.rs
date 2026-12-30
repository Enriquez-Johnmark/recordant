//! The Scan to email page (W10.4, D-256), one of the company's settings: its
//! address, who may send to it, and what was held. For admins (403 for anyone
//! else), and a 404 where no mail is taken in.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;

use crate::abilities::{self, Ability};
use crate::models::User;
use crate::reentry;
use crate::scan_mail::{self, LettingIn, NewSender};

const PAGE: &str = "/scan-to-email";

async fn admin(session: &Session, user: i64) -> laravel::Result<Ulid> {
    Ok(abilities::require(session, user, Ability::Admin)
        .await?
        .company)
}

fn back(said: &str) -> laravel::Result<Redirect> {
    inertia::flash("status", said)?;
    Ok(Redirect::to(PAGE))
}

pub async fn index(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let company = admin(&session, user.id).await?;
    let page = scan_mail::page(company).await?;
    Ok(inertia::render(
        "scan-to-email/Index",
        props! { page => page },
    ))
}

/// A company's address, or another in place of the one it has.
pub async fn make_address(
    user: Authenticated<User>,
    session: Session,
) -> laravel::Result<Redirect> {
    let company = admin(&session, user.id).await?;
    let reentered = reentry::require(&session)?;
    scan_mail::make_address(&reentered, company, user.id).await?;
    back("This is the company’s address from now on.")
}

pub async fn end_address(user: Authenticated<User>, session: Session) -> laravel::Result<Redirect> {
    let company = admin(&session, user.id).await?;
    scan_mail::end_address(company, user.id).await?;
    back("Stopped. Nothing sent to the address arrives any more.")
}

pub async fn approve(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<NewSender>,
) -> laravel::Result<Redirect> {
    let company = admin(&session, user.id).await?;
    scan_mail::approve(company, user.id, &form).await?;
    back("Sender approved.")
}

pub async fn remove_sender(
    user: Authenticated<User>,
    session: Session,
    Params(sender): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let company = admin(&session, user.id).await?;
    scan_mail::remove_sender(company, user.id, sender).await?;
    back("Sender removed. What they send from now on is held.")
}

pub async fn let_in(
    user: Authenticated<User>,
    session: Session,
    Params(mail): Params<Ulid>,
    Valid(form): Valid<LettingIn>,
) -> laravel::Result<Redirect> {
    let company = admin(&session, user.id).await?;
    scan_mail::let_in(company, user.id, mail, &form).await?;
    back("Let in. Its files are in the Inbox once they are checked.")
}

pub async fn remove(
    user: Authenticated<User>,
    session: Session,
    Params(mail): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let company = admin(&session, user.id).await?;
    scan_mail::remove(company, user.id, mail).await?;
    back("Removed, with its files.")
}
