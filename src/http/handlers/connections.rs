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
use crate::{reentry, routes, webhooks};

/// A new key, kept encrypted in the session for the one page view that shows
/// it, as new recovery codes are.
const NEW_KEY: &str = "connections.new_key";

/// A new secret of a webhook (W15.2), kept and shown the same way.
const NEW_SECRET: &str = "connections.new_secret";

async fn allowed(session: &Session, user: i64) -> laravel::Result<(Ulid, Abilities)> {
    let access = abilities::require(session, user, Ability::Connect).await?;
    Ok((access.company, access.abilities))
}

pub async fn index(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let (company, abilities) = allowed(&session, user.id).await?;
    let admin = abilities.has(Ability::Admin);
    let connections = connections::all(company, user.id, admin).await?;
    let new_key = shown_once(&session, NEW_KEY);
    let new_secret = shown_once(&session, NEW_SECRET);
    Ok(inertia::render(
        "connections/Index",
        props! {
            connections,
            new_key,
            new_secret,
            events => webhooks::Kind::ALL,
            everyones => admin,
            can_download => abilities.has(Ability::Download),
            days => DAYS,
            most => MOST,
            address => routes::api::PREFIX,
        },
    ))
}

fn shown_once(session: &Session, name: &str) -> Option<String> {
    let kept = session.get::<String>(name)?;
    session.forget(name);
    // Unreadable once the app's key was changed; there is another to be made
    // then.
    crypt::decrypt::<String>(&kept).ok()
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

/// Where a connection's software is told of what happens, and of what
/// (W15.2, D-241). It is its maker's alone: what it is told is what they see.
pub async fn set_webhook(
    user: Authenticated<User>,
    session: Session,
    Params(connection): Params<Ulid>,
    Valid(form): Valid<webhooks::Typed>,
) -> laravel::Result<Redirect> {
    let (company, _) = allowed(&session, user.id).await?;
    let reentered = reentry::require(&session)?;
    let secret = webhooks::set(&reentered, company, user.id, connection, &form).await?;
    if let Some(secret) = secret {
        session.put(NEW_SECRET, crypt::encrypt(&secret)?);
    }
    inertia::flash("status", "Saved. It is told of what happens from now on.")?;
    Ok(Redirect::to("/connections"))
}

pub async fn another_secret(
    user: Authenticated<User>,
    session: Session,
    Params(connection): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let (company, _) = allowed(&session, user.id).await?;
    let reentered = reentry::require(&session)?;
    let secret = webhooks::another_secret(&reentered, company, user.id, connection).await?;
    session.put(NEW_SECRET, crypt::encrypt(&secret)?);
    Ok(Redirect::to("/connections"))
}

pub async fn remove_webhook(
    user: Authenticated<User>,
    session: Session,
    Params(connection): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let (company, abilities) = allowed(&session, user.id).await?;
    let admin = abilities.has(Ability::Admin);
    webhooks::remove(company, user.id, admin, connection).await?;
    inertia::flash("status", "Removed. The software is told of nothing more.")?;
    Ok(Redirect::to("/connections"))
}

/// Send a message that says nothing, and say what came back.
pub async fn test_webhook(
    user: Authenticated<User>,
    session: Session,
    Params(connection): Params<Ulid>,
) -> laravel::Result<Redirect> {
    let (company, _) = allowed(&session, user.id).await?;
    let answer = webhooks::test(company, user.id, connection).await?;
    let said = match answer {
        answer if answer.taken() => "The software took the test message.".to_owned(),
        webhooks::Answer(0) => {
            "The software did not answer. Check the address, and that it can be reached from the internet.".to_owned()
        }
        webhooks::Answer(status) => format!("The software answered with error {status}."),
    };
    inertia::flash("status", said)?;
    Ok(Redirect::to("/connections"))
}
