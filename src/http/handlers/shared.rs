//! Share links (W12.1, D-248): making and ending one on a Document's page,
//! and what whoever has one sees, without an account. `src/sharing.rs`
//! decides who may and what still works; here a link that does not is one
//! page, whatever the reason.

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::crypt;
use laravel::hash::Password;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::{self, Ulid};

use crate::abilities::{self, Ability};
use crate::activity::{self, LinkUse, Origin};
use crate::http::handlers::versions;
use crate::models::User;
use crate::sharing::{self, Opened, Typed};
use crate::storage::Storage;
use crate::{reentry, serving};

/// A new link, kept encrypted in the session for the one page view that
/// shows it, as a connection's key is.
const NEW_LINK: &str = "sharing.new_link";
/// The number made up for this browser, which says nothing of whoever uses it.
const VISITOR: &str = "sharing.visitor";

/// A link that was just made, for the page of its Document alone.
pub(super) fn new_link(session: &Session, document: Ulid) -> Option<String> {
    let kept = session.get::<String>(NEW_LINK)?;
    session.forget(NEW_LINK);
    let (of, link) = crypt::decrypt::<(Ulid, String)>(&kept).ok()?;
    (of == document).then_some(link)
}

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Valid(form): Valid<Typed>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Download).await?;
    let reentered = reentry::require(&session)?;
    let link = sharing::make(&reentered, access.company, user.id, document, &form).await?;
    session.put(NEW_LINK, crypt::encrypt(&(document, link))?);
    Ok(Redirect::to(format!("/documents/{document}")))
}

pub async fn destroy(
    user: Authenticated<User>,
    session: Session,
    Params((document, link)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    sharing::end(access.company, user.id, document, link).await?;
    inertia::flash("shared", "Link ended. It opens nothing any more.")?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

/// What the session keeps once the link's password was right.
fn unlocked(link: &Opened) -> String {
    format!("sharing.unlocked.{}", link.id)
}

/// The link of `token` for this browser: none when it does not work, and
/// `Err` with it when its password is still to come.
async fn opened(session: &Session, token: &str) -> laravel::Result<Option<Result<Opened, Opened>>> {
    let Some(link) = sharing::open(token).await? else {
        return Ok(None);
    };
    let waits = link.needs_password() && session.get::<bool>(&unlocked(&link)) != Some(true);
    Ok(Some(if waits { Err(link) } else { Ok(link) }))
}

/// The same for the file and its pages, which have nothing to say.
async fn ready(session: &Session, token: &str) -> laravel::Result<Opened> {
    match opened(session, token).await? {
        Some(Ok(link)) => Ok(link),
        _ => laravel::abort!(404),
    }
}

fn visitor(session: &Session) -> Ulid {
    session.get::<Ulid>(VISITOR).unwrap_or_else(|| {
        let visitor = str::ulid();
        session.put(VISITOR, visitor);
        visitor
    })
}

/// Nothing here is for a search engine.
fn page(state: &str, shown: Option<sharing::Shown>) -> Page {
    inertia::render("shared/Show", props! { state => state, shared => shown })
        .with_header("x-robots-tag", "noindex, nofollow")
}

pub async fn show(
    session: Session,
    Params(token): Params<String>,
    request: Request,
) -> laravel::Result<Page> {
    let link = match opened(&session, &token).await? {
        None => return Ok(page("gone", None).with_status(404)),
        Some(Err(_)) => return Ok(page("password", None)),
        Some(Ok(link)) => link,
    };
    let visitor = visitor(&session);
    let what = LinkUse::Opened { visitor };
    let logged = activity::record_link(&link, what, &Origin::of(&request)).await?;
    Ok(match link.shown(logged).await? {
        Some(shown) => page("open", Some(shown)),
        None => page("gone", None).with_status(404),
    })
}

#[laravel::input]
#[validate(anyone)]
pub struct Unlocking {
    #[validate(required)]
    password: Password,
}

pub async fn unlock(
    session: Session,
    Params(token): Params<String>,
    Valid(form): Valid<Unlocking>,
) -> laravel::Result<Redirect> {
    // One that works no more says so on its page.
    if let Some(link) = sharing::open(&token).await? {
        link.try_password(&form.password).await?;
        session.put(&unlocked(&link), true);
    }
    Ok(Redirect::to(format!("/shared/{token}")))
}

pub async fn download(
    session: Session,
    storage: Section<Storage>,
    Params(token): Params<String>,
    request: Request,
) -> laravel::Result<Download> {
    let link = ready(&session, &token).await?;
    let given = serving::shared(&storage, &link, &Origin::of(&request)).await?;
    Ok(versions::saved(given))
}

pub async fn show_page(
    session: Session,
    storage: Section<Storage>,
    Params((token, number)): Params<(String, i32)>,
    request: Request,
) -> laravel::Result<Response> {
    let link = ready(&session, &token).await?;
    let origin = Origin::of(&request);
    let visitor = visitor(&session);
    let shown = serving::shared_page(&storage, &link, visitor, number, &origin).await?;
    Ok(versions::shown(shown))
}
