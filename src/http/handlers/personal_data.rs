//! The Personal data page (W11.4, D-215): what the company holds about one
//! person who asked, and erasing what may go. For admins whose role has
//! `export` too, as it gathers what is spread over the whole company; 403
//! for anyone else. The names are in the body of each request, never in an
//! address or the session (D-067).

use laravel::auth::Authenticated;
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::{ValidRequest, invalid};

use crate::abilities::{self, Ability};
use crate::activity::{Origin, Reader};
use crate::models::User;
use crate::personal_data::{self, CHANGED, MOST, MOST_AT_ONCE, MOST_NAMES};
use crate::{details, reentry};

async fn admin(session: &Session, user: i64) -> laravel::Result<(Ulid, Reader)> {
    let access = abilities::require(session, user, Ability::Admin).await?;
    access
        .abilities
        .require(Ability::Export, user, access.company)
        .await?;
    let reader = Reader {
        user,
        abilities: access.abilities,
    };
    Ok((access.company, reader))
}

pub async fn show(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    admin(&session, user.id).await?;
    Ok(page(None))
}

fn page(found: Option<personal_data::Found>) -> Page {
    inertia::render(
        "personal-data/Index",
        props! {
            found,
            most => MOST,
            most_names => MOST_NAMES,
            most_at_once => MOST_AT_ONCE,
        },
    )
}

/// The person's names, email, phone or TIN: one on each line.
#[laravel::input]
#[validate(authenticated)]
pub struct Person {
    #[validate(max_length(2000))]
    names: Option<String>,
}

impl Person {
    fn names(&self) -> laravel::Result<Vec<String>> {
        personal_data::names(self.names.as_deref().unwrap_or_default())
    }
}

pub async fn find(
    user: Authenticated<User>,
    session: Session,
    Valid(person): Valid<Person>,
) -> laravel::Result<Page> {
    let (company, reader) = admin(&session, user.id).await?;
    let found = personal_data::find(company, reader, &person.names()?).await?;
    Ok(page(Some(found)))
}

pub async fn download(
    user: Authenticated<User>,
    session: Session,
    person: ValidRequest<Person>,
) -> laravel::Result<Download> {
    let (company, reader) = admin(&session, user.id).await?;
    let names = person.names()?;
    let reentered = reentry::require(&session)?;
    let origin = Origin::of(person.request());
    // The receipt says the report is in the log.
    let (file, _logged) =
        personal_data::sheet(&reentered, company, reader, &names, &origin).await?;
    let name = format!("recordant-personal-data-{}.csv", details::today()?);
    Ok(Download::new(name, file))
}

#[laravel::input]
#[validate(authenticated)]
pub struct Entries {
    #[serde(default)]
    #[validate(each(max_length(26)))]
    entries: Vec<String>,
}

pub async fn erase(
    user: Authenticated<User>,
    session: Session,
    Valid(chosen): Valid<Entries>,
) -> laravel::Result<Redirect> {
    let (company, reader) = admin(&session, user.id).await?;
    let reentered = reentry::require(&session)?;
    let Ok(entries) = chosen
        .entries
        .iter()
        .map(|entry| entry.parse::<Ulid>())
        .collect::<Result<Vec<_>, _>>()
    else {
        invalid!(entries => CHANGED);
    };
    let erased = personal_data::erase_details(&reentered, company, reader, &entries).await?;
    let entries = if erased == 1 { "entry" } else { "entries" };
    inertia::flash("status", format!("Details of {erased} {entries} erased."))?;
    Ok(Redirect::to("/personal-data"))
}

/// Erase one Fact that names the person (D-222).
pub async fn erase_fact(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let (company, reader) = admin(&session, user.id).await?;
    let reentered = reentry::require(&session)?;
    personal_data::erase_fact(&reentered, company, reader, id).await?;
    inertia::flash("status", "Fact erased for good.")?;
    Ok(Redirect::to("/personal-data"))
}

/// Erase a deleted Contact for good, from the list of them.
pub async fn erase_contact(
    user: Authenticated<User>,
    session: Session,
    Params(id): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Admin).await?;
    let reentered = reentry::require(&session)?;
    personal_data::erase_contact(&reentered, access.company, user.id, id).await?;
    inertia::flash("status", "Contact erased for good.")?;
    Ok(Redirect::to("/contacts/deleted"))
}
