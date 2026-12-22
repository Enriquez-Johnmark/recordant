//! Related documents on a Document's page (W9.2, D-166): the list to choose
//! from, adding a relation and removing one. `src/relations.rs` decides who
//! may; each returns to the page it was done on.

use laravel::auth::Authenticated;
use laravel::inertia;
use laravel::prelude::*;
use laravel::str::Ulid;
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::abilities::{self, Ability};
use crate::models::User;
use crate::relations::{self, Relation};

#[laravel::query]
pub struct Looking {
    /// Part of a title or reference.
    #[default]
    text: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewRelation {
    #[validate(required, max_length(20))]
    relation: String,
    #[validate(required, max_length(26))]
    other: String,
}

pub async fn choices(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Query(looking): Query<Looking>,
) -> laravel::Result<Json<Value>> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let found = relations::choices(access.company, user.id, document, looking.text.trim()).await?;
    Ok(Json(json!({ "documents": found })))
}

pub async fn store(
    user: Authenticated<User>,
    session: Session,
    Params(document): Params<Ulid>,
    Valid(form): Valid<NewRelation>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    let Some(relation) = Relation::from_name(&form.relation) else {
        invalid!(relation => relations::UNKNOWN);
    };
    let Ok(other) = form.other.trim().parse::<Ulid>() else {
        invalid!(other => relations::CHOOSE);
    };
    relations::add(access.company, user.id, document, relation, other).await?;
    inertia::flash("status", "Related document added.")?;
    Ok(Redirect::to(format!("/documents/{document}")))
}

pub async fn destroy(
    user: Authenticated<User>,
    session: Session,
    Params((document, relation)): Params<(Ulid, Ulid)>,
) -> laravel::Result<Redirect> {
    let access = abilities::require(&session, user.id, Ability::Use).await?;
    relations::remove(access.company, user.id, document, relation).await?;
    inertia::flash("status", "Relation removed. Both Documents stay.")?;
    Ok(Redirect::to(format!("/documents/{document}")))
}
