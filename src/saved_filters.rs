//! Saved filters of the Folder list (W2.12, D-160, D-110): the built-in ones
//! every company has, and those people keep under a name.
//!
//! - One works in whichever Folder is open, on the Documents directly in it.
//!   It names no Folder, so it cannot reveal one.
//! - It keeps what the list is asked for ([`Asked`]), never what was found:
//!   whoever opens it gets their own list, by the Folder check. A count
//!   beside one is that list's own total ([`document_list::count`]).
//! - It is private until its owner shares it with everyone in the company.
//!   A private one is a 404 to anyone else, an admin included; a shared one
//!   is changed, unshared or deleted by its owner or an admin.
//! - The Activity log says who saved, changed, shared, unshared and deleted
//!   one, and the name of a shared one, but never what it looks for (D-060).

use laravel::db::{self, Transaction};
use laravel::str::{self, Ulid};
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::abilities::{Abilities, Ability};
use crate::access::Gate;
use crate::activity::{self, Event};
use crate::document_list::{self, Answer, Asked, Sort};
use crate::document_types::{self, DocumentType};
use crate::{security, tenancy};

/// How many of the saved filters are buttons with a count; the rest are
/// under "More", without one.
pub const BUTTONS: usize = 3;

/// How many filters one person may keep in a company.
pub const MOST: i64 = 100;

/// A filter that asks for nothing.
pub const NOTHING_TO_SAVE: &str = "Choose a filter or an order first, then save it.";
/// A shared filter's name that another shared one has.
pub const NAME_TAKEN: &str = "A shared filter already has this name.";
/// One filter too many.
pub const TOO_MANY: &str = "You have 100 saved filters here. Delete one you no longer use first.";
/// What a colleague who may use a shared filter but not change it is told.
pub const NOT_YOURS: &str =
    "Only the person who saved this filter, or a company admin, can change it.";
/// Unsharing one whose owner has left: it would be nobody's.
pub const OWNER_LEFT: &str =
    "The person who saved this filter has left, so it can only stay shared or be deleted.";

/// A filter every company has. Nobody can change or delete one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltIn {
    NoOfficialVersion,
    ExpiringSoon,
    PaperKept,
}

impl BuiltIn {
    /// Every one, in the order the list shows them.
    pub const ALL: [Self; 3] = [Self::NoOfficialVersion, Self::ExpiringSoon, Self::PaperKept];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::NoOfficialVersion => "No Official version",
            Self::ExpiringSoon => "Expiring in 60 days",
            Self::PaperKept => "Paper original kept",
        }
    }

    fn asked(self) -> Asked {
        let nothing = Asked {
            page: 1,
            ..Asked::default()
        };
        match self {
            Self::NoOfficialVersion => Asked {
                official: Some(Answer::No),
                ..nothing
            },
            Self::ExpiringSoon => Asked {
                expires_within: Some(60),
                sort: Some(Sort::ExpiryDate),
                ..nothing
            },
            Self::PaperKept => Asked {
                paper: Some("kept".to_owned()),
                ..nothing
            },
        }
    }
}

/// A filter as the Folder list offers it to one person.
#[derive(Debug, Serialize)]
pub struct Quick {
    /// None for a built-in one.
    pub id: Option<Ulid>,
    pub name: String,
    /// Everyone in the company sees it; false for a built-in one.
    pub shared: bool,
    /// Who shared it, when that is someone else who still works here.
    pub shared_by: Option<String>,
    /// Whether this person may change, share, unshare or delete it.
    pub can_change: bool,
    /// What it asks the list for, under the address's own names.
    pub asked: Asked,
    /// The list asks for just this now.
    pub active: bool,
    /// How many Documents it finds here; none for one under "More".
    pub count: Option<i64>,
    /// It asks for a type or field the company no longer has, so what is
    /// left of it would find too much: it has no count and is not applied.
    pub outdated: bool,
}

/// A saved filter's row.
#[derive(Debug, db::FromRow)]
struct Saved {
    id: Ulid,
    name: String,
    owner_id: Option<i64>,
    owner: Option<String>,
    shared: bool,
    #[db(json)]
    asked: Asked,
}

/// Those `user` may use: their own, oldest first, then the ones colleagues
/// share.
async fn saved(tx: &mut Transaction<'_>, user: i64) -> laravel::Result<Vec<Saved>> {
    db::query!(
        tx,
        "SELECT f.id, f.name, f.owner_id, u.name AS owner, f.private_to IS NULL AS shared, f.asked
         FROM saved_filters f
         LEFT JOIN users u ON u.id = f.owner_id
         WHERE f.private_to = {user} OR f.private_to IS NULL
         ORDER BY f.owner_id IS DISTINCT FROM {user}, f.id"
    )
    .select_as::<Saved>()
    .await
}

/// The filters the list of `folder` offers `user`, who has `abilities` and
/// asked for `asked`: the built-in ones, then the saved ones. `types` are
/// the company's Document types.
///
/// # Errors
///
/// Returns 404 when they cannot View the Folder, or the database's error.
pub async fn quick(
    tx: &mut Transaction<'_>,
    gate: &mut Gate,
    (user, abilities): (i64, Abilities),
    folder: Ulid,
    types: &[DocumentType],
    asked: &Asked,
) -> laravel::Result<Vec<Quick>> {
    let now = (asked.filter(), asked.order());
    let mut offered: Vec<Quick> = BuiltIn::ALL
        .into_iter()
        .map(|built_in| Quick {
            id: None,
            name: built_in.name().to_owned(),
            shared: false,
            shared_by: None,
            can_change: false,
            asked: built_in.asked(),
            active: false,
            count: None,
            outdated: false,
        })
        .collect();
    for filter in saved(tx, user).await? {
        let mine = filter.owner_id == Some(user);
        let named = filter
            .asked
            .document_type
            .and_then(|id| document_types::find(types, id));
        let fitted = filter.asked.clone().fitting(named);
        offered.push(Quick {
            id: Some(filter.id),
            name: filter.name,
            shared: filter.shared,
            shared_by: filter.owner.filter(|_| filter.shared && !mine),
            can_change: mine || abilities.has(Ability::Admin),
            outdated: fitted != filter.asked,
            asked: filter.asked,
            active: false,
            count: None,
        });
    }
    let mut buttons = BuiltIn::ALL.len() + BUTTONS;
    for filter in offered.iter_mut().filter(|filter| !filter.outdated) {
        let asks = (filter.asked.filter(), filter.asked.order());
        filter.active = asks == now;
        if buttons > 0 {
            buttons -= 1;
            filter.count = Some(document_list::count(tx, gate, folder, &asks.0).await?);
        }
    }
    Ok(offered)
}

/// `asked`, fitted to the company, as a saved filter keeps it: only what is
/// set, and never the page.
async fn kept(tx: &mut Transaction<'_>, asked: Asked) -> laravel::Result<String> {
    let asked = serde_json::to_value(asked.fitted(tx).await?)?;
    let mut kept = match asked {
        Value::Object(asked) => asked,
        _ => Map::new(),
    };
    kept.retain(|key, value| key != "page" && !value.is_null());
    if kept.is_empty() {
        invalid!(name => NOTHING_TO_SAVE);
    }
    Ok(Value::Object(kept).to_string())
}

/// Save what `asked` asks for as `name`, for `actor` alone.
///
/// # Errors
///
/// A form error under `name` when it asks for nothing or `actor` has too
/// many, or the database's error.
pub async fn save(company: Ulid, actor: i64, name: &str, asked: Asked) -> laravel::Result<Ulid> {
    let id = str::ulid();
    tenancy::within(company, async |tx| {
        let asked = kept(tx, asked).await?;
        let owned: Option<i64> = db::query!(
            tx,
            "SELECT count(*) FROM saved_filters WHERE owner_id = {actor}"
        )
        .scalar()
        .await?;
        if owned.unwrap_or_default() >= MOST {
            invalid!(name => TOO_MANY);
        }
        db::query!(
            tx,
            "INSERT INTO saved_filters (company_id, id, name, asked, owner_id, private_to)
             VALUES ({company}, {id}, {name}, {asked}::jsonb, {actor}, {actor})"
        )
        .insert()
        .await?;
        let event = Event::FilterSaved { filter: id };
        activity::record(tx, company, Some(actor), &event).await
    })
    .await?;
    Ok(id)
}

/// Run `change` on `filter` for its owner, or for an admin when it is
/// shared, with the row locked. A colleague who may only use it gets a 403,
/// in the Security log once the transaction has rolled back (D-148).
async fn changing(
    company: Ulid,
    (actor, abilities): (i64, Abilities),
    filter: Ulid,
    change: impl AsyncFnOnce(&mut Transaction<'_>, Saved) -> laravel::Result<()>,
) -> laravel::Result<()> {
    let mut refused = false;
    let changed = tenancy::within(company, async |tx| {
        let saved = db::query!(
            tx,
            "SELECT id, name, owner_id, NULL::text AS owner, private_to IS NULL AS shared, asked
             FROM saved_filters
             WHERE id = {filter} AND (private_to = {actor} OR private_to IS NULL)
             FOR UPDATE"
        )
        .select_as::<Saved>()
        .await?
        .pop();
        let Some(saved) = saved else {
            laravel::abort!(404)
        };
        if saved.owner_id != Some(actor) && !abilities.has(Ability::Admin) {
            refused = true;
            laravel::abort!(403, NOT_YOURS);
        }
        change(tx, saved).await
    })
    .await;
    if refused {
        security::record_or_report(security::Event::AccessRefused {
            user: actor,
            company: Some(company),
            reason: security::Reason::Missing(Ability::Admin),
        })
        .await;
    }
    match changed {
        Err(error) if name_clash(&error) => invalid!(name => NAME_TAKEN),
        other => other,
    }
}

fn name_clash(error: &laravel::Error) -> bool {
    format!("{error:#}").contains("saved_filters_one_shared_name")
}

/// Name `filter` `name`, and have it look for `asked` from now on when that
/// is given.
///
/// # Errors
///
/// 404 for one `by` cannot use, 403 for a colleague's; a form error under
/// `name` when it is taken or `asked` asks for nothing; or the database's
/// error.
pub async fn change(
    company: Ulid,
    by: (i64, Abilities),
    filter: Ulid,
    name: &str,
    asked: Option<Asked>,
) -> laravel::Result<()> {
    changing(company, by, filter, async |tx, old| {
        let asked = match asked {
            Some(asked) => Some(kept(tx, asked).await?),
            None => None,
        };
        let changed = db::query!(
            tx,
            "UPDATE saved_filters
             SET name = {name}, asked = coalesce({asked}::jsonb, asked), updated_at = now()
             WHERE id = {old.id}
               AND (name, asked) IS DISTINCT FROM ({name}, coalesce({asked}::jsonb, asked))"
        )
        .update()
        .await?;
        if changed == 0 {
            return Ok(());
        }
        let event = Event::FilterChanged {
            filter: old.id,
            shared: old.shared.then_some((old.name.as_str(), name)),
        };
        activity::record(tx, company, Some(by.0), &event).await
    })
    .await
}

/// Share `filter` with everyone in the company, or make it its owner's alone
/// again.
///
/// # Errors
///
/// As [`change`], and a form error under `shared` for one whose owner left.
pub async fn set_shared(
    company: Ulid,
    by: (i64, Abilities),
    filter: Ulid,
    shared: bool,
) -> laravel::Result<()> {
    changing(company, by, filter, async |tx, old| {
        if old.shared == shared {
            return Ok(());
        }
        if !shared && old.owner_id.is_none() {
            invalid!(shared => OWNER_LEFT);
        }
        db::query!(
            tx,
            "UPDATE saved_filters
             SET private_to = CASE WHEN {shared} THEN NULL ELSE owner_id END, updated_at = now()
             WHERE id = {old.id}"
        )
        .update()
        .await?;
        let (filter, name) = (old.id, old.name.as_str());
        let event = if shared {
            Event::FilterShared { filter, name }
        } else {
            Event::FilterUnshared { filter, name }
        };
        activity::record(tx, company, Some(by.0), &event).await
    })
    .await
}

/// Delete `filter`.
///
/// # Errors
///
/// 404 for one `by` cannot use, 403 for a colleague's, or the database's
/// error.
pub async fn delete(company: Ulid, by: (i64, Abilities), filter: Ulid) -> laravel::Result<()> {
    changing(company, by, filter, async |tx, old| {
        db::query!(tx, "DELETE FROM saved_filters WHERE id = {old.id}")
            .delete()
            .await?;
        let event = Event::FilterDeleted {
            filter: old.id,
            shared: old.shared.then_some(old.name.as_str()),
        };
        activity::record(tx, company, Some(by.0), &event).await
    })
    .await
}
