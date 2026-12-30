use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::abilities::{self, Abilities, Ability};
use crate::access;
use crate::ai;
use crate::language::filipino_is_offered;
use crate::leaving;
use crate::mail::manila;
use crate::models::User;
use crate::notifications;
use crate::portal;
use crate::projects::{self, Word};
use crate::scan_mail::ScanMail;
use crate::support;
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
    /// How many notifications they have not read (W10.5), up to 100.
    unread: usize,
    /// How many files wait in the Inbox for them to file (D-111), up to 100.
    to_file: i64,
    /// Until when its records can be read, its contract having ended (W7.3),
    /// in Manila time. Nothing can be changed any more.
    readable_until: Option<String>,
    /// Until when someone of our staff was let in (W9.1), in UTC.
    support_until: Option<String>,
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
                let reviewer = abilities::for_session(&session_for_company, user_id)
                    .await?
                    .has(Ability::InboxReview);
                let visit = support::visit(&session_for_company, user_id).await?;
                let (projects, ended, unread, to_file) = tenancy::within(company.id, async |tx| {
                    // Our staff have no Inbox there (W9.1).
                    let to_file = match visit {
                        Some(_) => 0,
                        None => access::to_file(tx, (user_id, reviewer)).await?,
                    };
                    Ok((
                        projects::word(tx).await?,
                        leaving::since(tx, company.id).await?,
                        notifications::unread(tx, user_id).await?,
                        to_file,
                    ))
                })
                .await?;
                let until = ended.map(leaving::last_day).transpose()?;
                Ok(Some(Working {
                    id: company.id,
                    name: company.name,
                    others,
                    projects,
                    unread,
                    to_file,
                    readable_until: until.map(|until| manila(until.as_second())),
                    support_until: visit.map(|visit| visit.until),
                }))
            }
            None => Ok::<_, laravel::Error>(None),
        });
        // Whether they have the client portal of a company they do not work
        // in (W12.2, D-250), for the way there.
        let portal = inertia::lazy(async move || match user_id {
            Some(user_id) => Ok(!portal::companies_of(user_id).await?.is_empty()),
            None => Ok::<_, laravel::Error>(false),
        });
        let user = user.map(|user| SharedUser {
            id: user.id,
            name: user.name,
            email: user.email,
            is_staff: user.is_staff,
        });

        Ok(props! {
            name => laravel::config().app.name.clone(),
            filipino => filipino_is_offered(),
            // Whether mail is taken in here at all (W10.4, D-256).
            scan_to_email => laravel::config().section::<ScanMail>().domain().is_some(),
            // And whether there is AI (W14.1, D-259).
            ai_help => ai::is_here(),
            auth => props! { user => user, can => can, company => company, portal => portal },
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
