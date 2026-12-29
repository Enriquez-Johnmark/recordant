//! The Connections page (W15.1, D-240): the other software that works in the
//! company through the API. For whoever has the ability to connect it (403
//! for anyone else), who sees their own; an admin sees and can end every one.

use laravel::auth::Authenticated;
use laravel::crypt;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::str::Ulid;

use crate::abilities::{self, Abilities, Ability};
use crate::connections::{self, DAYS, MOST, Typed};
use crate::models::User;
use crate::{reentry, routes};

/// A new key, kept encrypted in the session for the one page view that shows
/// it, as new recovery codes are.
const NEW_KEY: &str = "connections.new_key";

async fn allowed(session: &Session, user: i64) -> laravel::Result<(Ulid, Abilities)> {
    let access = abilities::require(session, user, Ability::Connect).await?;
    Ok((access.company, access.abilities))
}

pub async fn index(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let (company, abilities) = allowed(&session, user.id).await?;
    let admin = abilities.has(Ability::Admin);
    let connections = connections::all(company, user.id, admin).await?;
    let new_key = match session.get::<String>(NEW_KEY) {
        Some(kept) => {
            session.forget(NEW_KEY);
            // Unreadable once the app's key was changed; there is another to
            // be made then.
            crypt::decrypt::<String>(&kept).ok()
        }
        None => None,
    };
    Ok(inertia::render(
        "connections/Index",
        props! {
            connections,
            new_key,
            everyones => admin,
            can_download => abilities.has(Ability::Download),
            days => DAYS,
            most => MOST,
            address => routes::api::PREFIX,
        },
    ))
}

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Valid(form): Valid<Typed>,
) -> laravel::Result<Redirect> {
    let (company, _) = allowed(&session, user.id).await?;
    let reentered = reentry::require(&session)?;
    let key = connections::make(&reentered, company, user.id, &form).await?;
    session.put(NEW_KEY, crypt::encrypt(&key)?);
    Ok(Redirect::to("/connections"))
}

pub async fn end(
    user: Authenticated<User>,
    session: Session,
    Params(connection): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let (company, abilities) = allowed(&session, user.id).await?;
    let admin = abilities.has(Ability::Admin);
    connections::end(company, user.id, admin, connection).await?;
    inertia::flash("status", "Connection ended. Its key no longer works.")?;
    Ok(Redirect::to("/connections"))
}
