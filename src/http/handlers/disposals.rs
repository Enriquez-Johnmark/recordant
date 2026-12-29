//! Disposals (W11.3, D-237), beside Trash: a company's admins prepare one of
//! what is past its retention, and another admin approves it with the
//! password. `src/disposals.rs` decides.

use laravel::auth::Authenticated;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;

use crate::abilities::{self, Ability};
use crate::disposals::{self, Chosen};
use crate::models::User;
use crate::{details, reentry};

const PAGE: &str = "/disposals";

/// The company `user` runs.
async fn company(session: &Session, user: i64) -> laravel::Result<Ulid> {
    Ok(abilities::require(session, user, Ability::Admin)
        .await?
        .company)
}

#[laravel::query]
pub struct Asked {
    #[serde(default)]
    page: Option<i64>,
}

pub async fn index(
    user: Authenticated<User>,
    session: Session,
    Query(asked): Query<Asked>,
) -> laravel::Result<Page> {
    let company = company(&session, user.id).await?;
    let shown = disposals::page(company, user.id, asked.page).await?;
    Ok(inertia::render("disposals/Index", props! { shown }))
}

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Valid(chosen): Valid<Chosen>,
) -> laravel::Result<Redirect> {
    let company = company(&session, user.id).await?;
    let disposal = disposals::prepare(company, user.id, &chosen).await?;
    inertia::flash("status", "Disposal prepared. Nothing is deleted yet.")?;
    Ok(Redirect::to(format!("{PAGE}/{disposal}")))
}

pub async fn show(
    user: Authenticated<User>,
    session: Session,
    Params(disposal): Params<Ulid>,
) -> laravel::Result<Page> {
    let company = company(&session, user.id).await?;
    let shown = disposals::show(company, user.id, disposal).await?;
    Ok(inertia::render("disposals/Show", props! { shown }))
}

/// Take one Document out.
pub async fn take_out(
    user: Authenticated<User>,
    session: Session,
    Params((disposal, document)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Redirect> {
    let company = company(&session, user.id).await?;
    disposals::take_out(company, user.id, disposal, document).await?;
    inertia::flash("status", "Taken out. It stays as it is.")?;
    Ok(Redirect::to(format!("{PAGE}/{disposal}")))
}

pub async fn cancel(
    user: Authenticated<User>,
    session: Session,
    Params(disposal): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let company = company(&session, user.id).await?;
    disposals::cancel(company, user.id, disposal).await?;
    inertia::flash(
        "status",
        "Disposal cancelled. Its Documents stay as they are.",
    )?;
    Ok(Redirect::to(PAGE))
}

pub async fn approve(
    user: Authenticated<User>,
    session: Session,
    Params(disposal): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let company = company(&session, user.id).await?;
    let reentered = reentry::require(&session)?;
    let did = disposals::approve(&reentered, company, user.id, disposal).await?;
    let many = |many: usize| match many {
        1 => "1 Document".to_owned(),
        many => format!("{many} Documents"),
    };
    let left = match did.left {
        0 => String::new(),
        1 => " 1 Document stays: it can’t be disposed of any more.".to_owned(),
        left => format!(" {} stay: they can’t be disposed of any more.", many(left)),
    };
    inertia::flash(
        "status",
        format!("{} deleted for good.{left}", many(did.deleted)),
    )?;
    Ok(Redirect::to(format!("{PAGE}/{disposal}")))
}

pub async fn certificate(
    user: Authenticated<User>,
    session: Session,
    Params(disposal): Params<Ulid>,
) -> laravel::Result<Download> {
    let company = company(&session, user.id).await?;
    let text = disposals::certificate(company, user.id, disposal).await?;
    let name = format!("certificate-of-disposal-{}.txt", details::today()?);
    Ok(Download::new(name, text).with_header("content-type", "text/plain; charset=utf-8"))
}
