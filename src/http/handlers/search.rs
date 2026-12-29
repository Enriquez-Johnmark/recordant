//! The Search page (W4.6, D-204). A search is sent as a form and answered on
//! the page itself: what was typed is in no address, so in no log of
//! addresses and no bookmark, and nothing is flashed to the session (D-067).
//! Reloading the page empties it.

use std::collections::BTreeSet;
use std::time::Instant;

use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use serde::Serialize;

use crate::abilities::{self, Ability};
use crate::access::{self, Level};
use crate::fact_search::{self, Within};
use crate::facts::{self, Fact};
use crate::links::To;
use crate::meaning::Meaning;
use crate::models::User;
use crate::search::{self, Asked, PER_PAGE, Postgres, watch};
use crate::{contacts, details, document_types, projects, tenancy};

/// The form. Everything is read as text, so that a value of the wrong kind
/// is passed over like any other that does not fit, and never refused.
#[laravel::input]
#[validate(authenticated)]
pub struct Sent {
    text: Option<String>,
    as_typed: Option<String>,
    history: Option<String>,
    #[serde(rename = "type")]
    document_type: Option<String>,
    folder: Option<String>,
    contact: Option<String>,
    project: Option<String>,
    dated_from: Option<String>,
    dated_to: Option<String>,
    currency: Option<String>,
    amount_from: Option<String>,
    amount_to: Option<String>,
    status: Option<String>,
    sort: Option<String>,
    page: Option<String>,
    true_on: Option<String>,
}

impl From<Sent> for Asked {
    fn from(sent: Sent) -> Self {
        fn read<T: std::str::FromStr>(text: Option<String>) -> Option<T> {
            text?.trim().parse().ok()
        }
        Self {
            as_typed: sent.as_typed.as_deref() == Some("yes"),
            history: sent.history.as_deref() == Some("yes"),
            document_type: read(sent.document_type),
            folder: read(sent.folder),
            contact: read(sent.contact),
            project: read(sent.project),
            dated_from: read(sent.dated_from),
            dated_to: read(sent.dated_to),
            status: sent.status.as_deref().and_then(search::Status::from_name),
            sort: sent.sort.as_deref().and_then(search::Sort::from_name),
            page: read(sent.page),
            true_on: read(sent.true_on),
            text: sent.text,
            currency: sent.currency,
            amount_from: sent.amount_from,
            amount_to: sent.amount_to,
        }
    }
}

/// What a filter offers before anything was searched for.
#[derive(Serialize)]
struct Offered {
    id: Ulid,
    name: String,
}

/// The page with nothing searched for yet.
pub async fn index(
    user: Authenticated<User>,
    session: Session,
    meaning: Section<Meaning>,
) -> laravel::Result<Page> {
    page(&session, user.id, &meaning, Asked::default()).await
}

/// The page with what was found.
pub async fn store(
    user: Authenticated<User>,
    session: Session,
    meaning: Section<Meaning>,
    Valid(sent): Valid<Sent>,
) -> laravel::Result<Page> {
    let began = Instant::now();
    let page = page(&session, user.id, &meaning, sent.into()).await;
    tokio::time::sleep(search::rest_of_the_step(began.elapsed())).await;
    page
}

#[laravel::input]
#[validate(authenticated)]
pub struct Typed {
    text: Option<String>,
}

/// What to suggest for what was typed so far (W14.8). It comes in the body,
/// like a search, and no search is counted.
pub async fn suggest(
    user: Authenticated<User>,
    session: Session,
    Valid(typed): Valid<Typed>,
) -> laravel::Result<Json<Vec<search::Suggestion>>> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let began = Instant::now();
    let text = typed.text.unwrap_or_default();
    let found = tenancy::within(access.company, async |tx| {
        let seen = access::folders(tx, user.id, Level::View).await?;
        search::suggestions(tx, &Postgres, user.id, &text, &seen).await
    })
    .await;
    tokio::time::sleep(search::rest_of_the_step(began.elapsed())).await;
    found.map(Json)
}

async fn page(
    session: &Session,
    user: i64,
    meaning: &Meaning,
    mut asked: Asked,
) -> laravel::Result<Page> {
    let access = abilities::require(session, user, Ability::Use).await?;
    // Before the database is asked, so that no connection waits for it.
    let question = match asked.of_facts() {
        Some(text) => Some(fact_search::understood(meaning, text).await),
        None => None,
    };
    let (answer, facts, types, folders, contact, project, history) =
        access::within(access.company, user, async |tx, gate| {
            let contact = match asked.contact {
                Some(id) => contacts::name_of(tx, id).await?,
                None => None,
            };
            let project = match asked.project {
                Some(id) => projects::name_of(tx, id).await?,
                None => None,
            };
            // None of this company's: as if it had not been asked for.
            asked.contact = asked.contact.filter(|_| contact.is_some());
            asked.project = asked.project.filter(|_| project.is_some());
            let types = document_types::all(tx).await?;
            let folders = access::folders(tx, user, Level::View).await?;
            let began = Instant::now();
            let about = asked.contact.map(|id| (To::Contact, id));
            let about = about.or(asked.project.map(|id| (To::Project, id)));
            let on = asked.day_of_facts().map_or_else(details::today, Ok)?;
            let answer = search::find(tx, &Postgres, user, asked, &types, &folders).await?;
            if let Some(answer) = &answer {
                watch::count(tx, answer, began.elapsed()).await?;
            }
            let facts = match question {
                Some(question) => {
                    let within = Within { on, about };
                    let found = fact_search::find(tx, gate, &question, within).await?;
                    // What a Fact says is read here as on its own page (F14.23).
                    let shown: BTreeSet<_> = found.facts.iter().map(Fact::is_about).collect();
                    for about in shown {
                        facts::looked(tx, access.company, user, about).await?;
                    }
                    Some(found)
                }
                None => None,
            };
            let types: Vec<Offered> = types
                .into_iter()
                .map(|one| Offered {
                    id: one.id,
                    name: one.name,
                })
                .collect();
            // Whoever only Views is told of no older Version (D-053), so not of
            // a way to look in them either.
            let history = folders.iter().any(|one| one.level >= Level::Contribute);
            let folders: Vec<Offered> = folders
                .into_iter()
                .map(|one| Offered {
                    id: one.id,
                    name: one.path,
                })
                .collect();
            Ok((answer, facts, types, folders, contact, project, history))
        })
        .await?;
    let per_page = PER_PAGE;
    Ok(inertia::render(
        "Search",
        props! { answer, facts, types, folders, contact, project, history, per_page },
    ))
}
