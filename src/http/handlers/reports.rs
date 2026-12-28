//! The Reports page (W10.7, D-232), for everyone who works in the company,
//! and each report as a CSV, which also needs `export` and a password
//! re-entry.

use laravel::auth::Authenticated;
use laravel::http::{Download, Request};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::abilities::{self, Ability};
use crate::activity::Origin;
use crate::models::User;
use crate::reports::{self, Asked, MOST_ROWS, Viewer};
use crate::{details, reentry};

pub async fn show(
    user: Authenticated<User>,
    session: Session,
    Query(asked): Query<Asked>,
) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let viewer = Viewer {
        user: user.id,
        abilities: access.abilities,
    };
    let shown = reports::page(access.company, viewer, asked).await?;
    let everyone = access.abilities.has(Ability::InboxReview);
    Ok(inertia::render(
        "reports/Index",
        props! {
            shown => shown,
            everyone => everyone,
        },
    ))
}

/// The whole report, as a file.
pub async fn export(
    user: Authenticated<User>,
    session: Session,
    Query(asked): Query<Asked>,
    request: Request,
) -> laravel::Result<Download> {
    let access = abilities::require(&session, user.id, Ability::Export).await?;
    access
        .abilities
        .require(Ability::Use, user.id, access.company)
        .await?;
    let reentered = reentry::require(&session)?;
    let viewer = Viewer {
        user: user.id,
        abilities: access.abilities,
    };
    let origin = Origin::of(&request);
    // The receipt says the report is in the log.
    let (file, _logged) = reports::export(
        &reentered,
        access.company,
        viewer,
        asked,
        MOST_ROWS,
        &origin,
    )
    .await?;
    let name = format!(
        "recordant-report-{}-{}.csv",
        asked.report.name(),
        details::today()?
    );
    Ok(Download::new(name, file))
}
