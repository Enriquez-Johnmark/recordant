//! The Trash page (W2.10, D-155): the Documents and single Versions the
//! person may restore, one at a time, and for company admins, deleting one
//! permanently after a re-entry, with a category and a reason. The page is
//! for everyone who works in the company, and is the same whether Trash is
//! empty or holds only what they may not see (D-056).
//!
//! Moving something to Trash is here too, from the Document page (W2.13): a
//! Version's move returns there, and the whole Document's to its Folder.

use std::time::Instant;

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::invalid;

use crate::abilities::{self, Ability};
use crate::models::User;
use crate::search::rest_of_the_step;
use crate::trash::{self, Category, Listed};
use crate::{reentry, versions};

/// What a permanent delete without a category is told.
pub const CATEGORY_NEEDED: &str = "Choose why this is deleted.";

/// What a permanent delete without a reason is told.
pub const REASON_NEEDED: &str = "Say why this is deleted. The Activity log keeps the reason.";

pub async fn show(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let listed = trash::list(access.company, user.id, access.abilities).await?;
    Ok(page(listed, None))
}

/// What to look for in Trash. It stays on the page and in no address, as on
/// the Search page (D-067).
#[laravel::input]
#[validate(authenticated)]
pub struct Sought {
    text: Option<String>,
}

pub async fn search(
    user: Authenticated<User>,
    session: Session,
    Valid(sought): Valid<Sought>,
) -> laravel::Result<Page> {
    let began = Instant::now();
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let text = sought.text.unwrap_or_default();
    let listed = trash::search(access.company, user.id, access.abilities, &text).await?;
    // How fast it comes says nothing of closed Folders (D-206).
    tokio::time::sleep(rest_of_the_step(began.elapsed())).await;
    Ok(page(
        listed,
        Some(text).filter(|text| !text.trim().is_empty()),
    ))
}

fn page(listed: Listed, sought: Option<String>) -> Page {
    let Listed { items, can_search } = listed;
    inertia::render("trash/Index", props! { items, can_search, sought })
}

pub async fn trash_document(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let folder = trash::trash_document(access.company, user.id, document).await?;
    inertia::flash("status", "Document moved to Trash.")?;
    Ok(Redirect::to(format!("/folders?folder={folder}")))
}

pub async fn trash_version(
    user: Authenticated<User>,
    session: Session,
    Params(version): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let document = versions::trash(access.company, user.id, version).await?;
    inertia::flash("status", "Version moved to Trash.")?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

pub async fn restore_document(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    trash::restore_document(access.company, user.id, document).await?;
    inertia::flash("status", "Document restored to its Folder.")?;
    Ok(Redirect::to("/trash"))
}

pub async fn restore_version(
    user: Authenticated<User>,
    session: Session,
    Params(version): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    versions::restore(access.company, user.id, version).await?;
    inertia::flash("status", "Version restored to its Document.")?;
    Ok(Redirect::to("/trash"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct Deletion {
    #[serde(default)]
    #[validate(max_length(20))]
    category: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    reason: Option<String>,
}

impl Deletion {
    /// The category and the reason, both required. The default middleware
    /// trims what was typed and makes a blank none.
    fn given(&self) -> laravel::Result<(Category, &str)> {
        let Some(category) = self.category.as_deref().and_then(Category::from_name) else {
            invalid!(category => CATEGORY_NEEDED);
        };
        let Some(reason) = self.reason.as_deref() else {
            invalid!(reason => REASON_NEEDED);
        };
        Ok((category, reason))
    }
}

pub async fn destroy_document(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Valid(form): Valid<Deletion>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    let (category, reason) = form.given()?;
    trash::delete_document(
        &reentered,
        access.company,
        user.id,
        access.abilities,
        document,
        category,
        reason,
    )
    .await?;
    inertia::flash("status", "Document deleted permanently.")?;
    Ok(Redirect::to("/trash"))
}

pub async fn destroy_version(
    user: Authenticated<User>,
    session: Session,
    Params(version): Params<Ulid>,
    Valid(form): Valid<Deletion>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    let (category, reason) = form.given()?;
    trash::delete_version(
        &reentered,
        access.company,
        user.id,
        access.abilities,
        version,
        category,
        reason,
    )
    .await?;
    inertia::flash("status", "Version deleted permanently.")?;
    Ok(Redirect::to("/trash"))
}
