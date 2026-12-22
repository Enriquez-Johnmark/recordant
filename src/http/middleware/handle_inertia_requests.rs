use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::abilities::{self, Abilities};
use crate::models::User;
use crate::projects::{self, Word};
use crate::tenancy::{self, Named};

pub struct HandleInertiaRequests;

#[derive(Serialize)]
struct SharedUser {
    id: i64,
    name: String,
    email: String,
    /// Our staff (W1.1): the page shows the console in place of company pages.
    is_staff: bool,
}

/// The company being worked in and the person's other active companies, for
/// the switcher (W1.5, D-146). Its id goes back with every request from the
/// page, so a tab drawn for another company is refused.
#[derive(Serialize)]
struct Working {
    id: laravel::str::Ulid,
    name: String,
    others: Vec<Named>,
    /// What it calls its Projects (W6.2), for the sidebar and every page.
    projects: Word,
}

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user: Option<User> = request.user().await?;
        // What the person may do in their current company (W1.8), so pages
        // leave out buttons they may not use. Evaluated when the page renders,
        // after the handler, so it follows a company switch in the handler.
        let session = request.session()?.clone();
        let user_id = user.as_ref().map(|user| user.id);
        let can = inertia::lazy(async move || match user_id {
            Some(user_id) => abilities::for_session(&session, user_id).await,
            None => Ok(Abilities::NONE),
        });
        // The company being worked in, named in the sidebar (D-142, D-124),
        // with the others the person can switch to (W1.5, D-146).
        let session_for_company = request.session()?.clone();
        let company = inertia::lazy(async move || match user_id {
            Some(user_id) => {
                let working = tenancy::working(&session_for_company, user_id).await?;
                let Some((company, others)) = working else {
                    return Ok(None);
                };
                Ok(Some(Working {
                    id: company.id,
                    name: company.name,
                    others,
                    projects: tenancy::within(company.id, async |tx| projects::word(tx).await)
                        .await?,
                }))
            }
            None => Ok::<_, laravel::Error>(None),
        });
        let user = user.map(|user| SharedUser {
            id: user.id,
            name: user.name,
            email: user.email,
            is_staff: user.is_staff,
        });

        Ok(props! {
            name => laravel::config().app.name.clone(),
            auth => props! { user => user, can => can, company => company },
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }

    fn configure(&self, config: inertia::Config) -> inertia::Config {
        // Back button can't show pages after logout.
        config.encrypt_history(true)
    }
}
