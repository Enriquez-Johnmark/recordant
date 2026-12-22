//! The Activity page (W5.4, D-162): the company's log, for its admins, and
//! its export as a CSV, which also needs `export` and a password re-entry.

use laravel::auth::Authenticated;
use laravel::http::{Download, Request};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::abilities::{self, Ability};
use crate::activity::{Origin, Reader};
use crate::activity_list::{self, Asked, MOST_ROWS};
use crate::models::User;
use crate::{reentry, tenancy};

pub async fn show(
    user: Authenticated<User>,
    session: Session,
    Query(asked): Query<Asked>,
) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reader = Reader {
        user: user.id,
        abilities: access.abilities,
    };
    let page = tenancy::within(access.company, async |tx| {
        activity_list::page(tx, reader, asked).await
    })
    .await?;
    Ok(inertia::render(
        "activity/Index",
        props! {
            entries => page.entries,
            asked => page.asked,
            about => page.about,
            people => page.people,
            older => page.older,
            newer => page.newer,
            kinds => page.kinds,
        },
    ))
}

/// The entries the page's filters find, as a file.
pub async fn export(
    user: Authenticated<User>,
    session: Session,
    Query(asked): Query<Asked>,
    request: Request,
) -> laravel::Result<Download> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    access
        .abilities
        .require(Ability::Export, user.id, access.company)
        .await?;
    let reentered = reentry::require(&session)?;
    let reader = Reader {
        user: user.id,
        abilities: access.abilities,
    };
    let origin = Origin::of(&request);
    // The receipt says the export is in the log (D-162).
    let (file, _logged) = activity_list::export(
        &reentered,
        access.company,
        reader,
        asked,
        MOST_ROWS,
        &origin,
    )
    .await?;
    Ok(Download::new(activity_list::file_name()?, file))
}
