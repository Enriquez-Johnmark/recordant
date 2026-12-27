//! Making a Document from a template (W14.10, D-217): the templates a person
//! can use with how to make one, the form, and what it asks for. It takes the
//! `download` ability, since what is in the template goes into a Document of
//! theirs, and Contribute on some Folder. `src/templates.rs` does the rest.

use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;

use super::files::Attach;
use crate::abilities::{self, Ability};
use crate::access::{self, Level};
use crate::links::{Chosen, To};
use crate::models::User;
use crate::templates::{self, Wanted};
use crate::{contacts, projects};

/// Whom it is for, when they came from that page.
#[laravel::query]
pub struct For {
    contact: Option<String>,
    project: Option<String>,
}

pub async fn index(
    user: Authenticated<User>,
    session: Session,
    Query(whom): Query<For>,
) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Download).await?;
    let (templates, places) = access::within(access.company, user.id, async |tx, gate| {
        let seen = access::folders(tx, user.id, Level::View).await?;
        let word = projects::word(tx).await?;
        let templates = templates::list(tx, gate, &seen, None).await?;
        Ok((templates, templates::every_place(&word)))
    })
    .await?;
    Ok(inertia::render(
        "templates/Index",
        props! {
            templates,
            places,
            contact => whom.contact,
            project => whom.project,
        },
    ))
}

pub async fn show(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Query(whom): Query<For>,
) -> laravel::Result<Page> {
    let access = abilities::require(&session, user.id, Ability::Download).await?;
    let id = |typed: Option<String>| typed.and_then(|typed| typed.trim().parse::<Ulid>().ok());
    let (contact, project) = (id(whom.contact), id(whom.project));
    let (template, attach, contact, project) =
        access::within(access.company, user.id, async |tx, gate| {
            let mut seen = access::folders(tx, user.id, Level::View).await?;
            let Some(template) = templates::list(tx, gate, &seen, Some(document))
                .await?
                .pop()
            else {
                laravel::abort!(404)
            };
            let contact = match contact {
                Some(id) => contacts::name_of(tx, id).await?.map(|name| (id, name)),
                None => None,
            };
            let project = match project {
                Some(id) => projects::name_of(tx, id).await?.map(|name| (id, name)),
                None => None,
            };
            seen.retain(|folder| folder.level >= Level::Contribute);
            Ok((template, Attach::of(tx, seen).await?, contact, project))
        })
        .await?;
    Ok(inertia::render(
        "templates/Show",
        props! {
            template,
            // None for someone who can file nowhere.
            attach,
            contact,
            project,
        },
    ))
}

/// What to make. An id that is none of the company's is told so as one that
/// does not fit.
#[laravel::input]
#[validate(authenticated)]
pub struct Making {
    #[serde(default)]
    #[validate(max_length(200))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_length(26))]
    document_type: Option<String>,
    #[serde(default)]
    #[validate(max_length(26))]
    folder: Option<String>,
    #[serde(default)]
    #[validate(max_length(200))]
    contact: Option<String>,
    #[serde(default)]
    #[validate(max_length(26))]
    contact_link_type: Option<String>,
    #[serde(default)]
    #[validate(max_length(200))]
    project: Option<String>,
    #[serde(default)]
    #[validate(max_length(26))]
    project_link_type: Option<String>,
}

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Valid(form): Valid<Making>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Download).await?;
    let (company, user) = (access.company, user.id);
    let id = |typed: Option<String>| typed.and_then(|typed| typed.trim().parse().ok());
    let wanted = Wanted {
        name: form.name.as_deref().unwrap_or_default(),
        document_type: id(form.document_type),
        folder: id(form.folder),
        contact: Chosen {
            to: To::Contact,
            id: form.contact,
            link_type: form.contact_link_type,
        },
        project: Chosen {
            to: To::Project,
            id: form.project,
            link_type: form.project_link_type,
        },
    };
    let (to, record) = access::within(company, user, async |tx, gate| {
        templates::start(tx, gate, company, user, document, wanted).await
    })
    .await?;
    inertia::flash(
        "status",
        "The Document is being made. It is here in a moment, as a Draft to read before it is sent.",
    )?;
    Ok(Redirect::to(match to {
        To::Contact => format!("/contacts/{record}"),
        To::Project => format!("/projects/{record}"),
    }))
}
