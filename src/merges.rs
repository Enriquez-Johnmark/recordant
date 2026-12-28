//! Merging duplicates (W14.13, F14.27, D-225): two Contacts, or two Projects,
//! that are one and the same. A company admin says which one is kept. The
//! other leaves every list and points to it (`merged_into`), and nothing of
//! it moves: its Links, its Facts and the Projects it is the main Contact of
//! still name it. Whoever shows or looks up something by a Contact or a
//! Project therefore asks [`one_subject`] for all of the ids that are one,
//! and shows the name of the one that was kept. Taking the pointer away
//! undoes a merge whole.
//!
//! One that others were merged into is never merged itself, which the
//! database refuses too, so there is never more than one pointer to follow.

use laravel::db::{self, Transaction};
use laravel::str::Ulid;
use laravel::validation::invalid;
use serde::Serialize;

use crate::activity::{self, Event};
use crate::links::To;
use crate::{projects, tenancy};

pub const CHOOSE: &str = "Choose the duplicate from the list.";
pub const THE_SAME: &str = "Choose another one: this is the one you keep.";

/// The one that `id` was merged into, when it was.
///
/// # Errors
///
/// Returns the database's error.
pub async fn kept_for(
    tx: &mut Transaction<'_>,
    (to, id): (To, Ulid),
) -> laravel::Result<Option<Ulid>> {
    let (contact, project) = to.either(id);
    let kept = db::query!(
        tx,
        "SELECT merged_into FROM contacts WHERE id = {contact} AND merged_into IS NOT NULL
         UNION ALL
         SELECT merged_into FROM projects WHERE id = {project} AND merged_into IS NOT NULL"
    )
    .select_one_as::<(Ulid,)>()
    .await?;
    Ok(kept.map(|(kept,)| kept))
}

/// `id`, or the one it was merged into: for what was chosen or opened before
/// the merge.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn standing(
    tx: &mut Transaction<'_>,
    record: (To, Ulid),
) -> laravel::Result<Ulid> {
    Ok(kept_for(tx, record).await?.unwrap_or(record.1))
}

/// Every id that is one with `id`, itself among them, with commas between:
/// the one that was kept and those merged into it.
///
/// # Errors
///
/// Returns the database's error.
pub(crate) async fn one_subject(
    tx: &mut Transaction<'_>,
    (to, id): (To, Ulid),
) -> laravel::Result<String> {
    let (contact, project) = to.either(id);
    let ids: Option<String> = db::query!(
        tx,
        "WITH kept AS MATERIALIZED (
             SELECT coalesce(c.merged_into, c.id) AS id FROM contacts c WHERE c.id = {contact}
             UNION ALL
             SELECT coalesce(p.merged_into, p.id) FROM projects p WHERE p.id = {project}
         )
         SELECT coalesce(string_agg(one.id, ','), '')
         FROM (SELECT k.id FROM kept k
               UNION ALL SELECT c.id FROM kept k JOIN contacts c ON c.merged_into = k.id
               UNION ALL SELECT p.id FROM kept k JOIN projects p ON p.merged_into = k.id) one"
    )
    .scalar()
    .await?;
    Ok(ids.unwrap_or_default())
}

/// Something recorded of one that was merged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Detail {
    pub label: &'static str,
    pub value: String,
}

/// One that was merged into another, for that one's page: nothing recorded
/// of it is copied, so it is still said here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Merged {
    pub id: Ulid,
    pub name: String,
    /// When, in UTC, and by whom; none when they have left the company.
    pub at: String,
    pub by: Option<String>,
    pub details: Vec<Detail>,
}

/// Those of `details` that are recorded.
pub(crate) fn recorded<const N: usize>(
    details: [(&'static str, Option<String>); N],
) -> Vec<Detail> {
    details
        .into_iter()
        .filter_map(|(label, value)| value.map(|value| Detail { label, value }))
        .collect()
}

/// Merge `duplicate`, as typed, into `kept`, for a company admin: the
/// handler checks the ability. Gives the duplicate's name.
///
/// # Errors
///
/// 404 for one to keep that is deleted, merged or not the company's, a form
/// error for a duplicate that does not fit, or the database's error.
pub async fn merge(
    company: Ulid,
    actor: i64,
    (to, kept): (To, Ulid),
    duplicate: Option<&str>,
) -> laravel::Result<String> {
    tenancy::within(company, async |tx| {
        let duplicate = duplicate.and_then(|typed| typed.trim().parse::<Ulid>().ok());
        let both = activity::listed(&[Some(kept), duplicate].into_iter().flatten().collect::<Vec<_>>());
        // Both are held, always in the same order, so that two people who
        // merge each into the other take turns.
        let found = match to {
            To::Contact => db::query!(
                tx,
                "SELECT id, name FROM contacts
                 WHERE id = ANY (string_to_array({both}, ',')) AND deleted_at IS NULL ORDER BY id FOR UPDATE"
            ),
            To::Project => db::query!(
                tx,
                "SELECT id, name FROM projects
                 WHERE id = ANY (string_to_array({both}, ',')) AND deleted_at IS NULL ORDER BY id FOR UPDATE"
            ),
        }
        .select_as::<(Ulid, String)>()
        .await?;
        if !found.iter().any(|(id, _)| *id == kept) {
            laravel::abort!(404)
        }
        if duplicate == Some(kept) {
            invalid!(duplicate => THE_SAME);
        }
        let Some((id, name)) = found.into_iter().find(|(id, _)| Some(*id) == duplicate) else {
            invalid!(duplicate => CHOOSE);
        };
        if one_subject(tx, (to, id)).await?.contains(',') {
            invalid!(duplicate => format!(
                "Others were merged into “{name}”. Undo that on its page first, or keep “{name}” and merge this one into it."
            ));
        }
        match to {
            To::Contact => db::query!(
                tx,
                "UPDATE contacts SET merged_into = {kept}, deleted_at = now(), deleted_by = {actor}, updated_at = now()
                 WHERE id = {id}"
            ),
            To::Project => db::query!(
                tx,
                "UPDATE projects SET merged_into = {kept}, deleted_at = now(), deleted_by = {actor}, updated_at = now(),
                                     revision = revision + 1
                 WHERE id = {id}"
            ),
        }
        .update()
        .await?;
        let event = Event::Merged {
            to,
            kept,
            merged: id,
            undone: false,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        Ok(name)
    })
    .await
}

/// Undo that `merged` was merged into `kept`: it is back in the lists with
/// everything that is its own. Gives its name.
///
/// # Errors
///
/// 404 for one that was not merged into it, or was erased since; a form
/// error when a Project's code was given to another meanwhile; or the
/// database's error.
pub async fn undo(
    company: Ulid,
    actor: i64,
    (to, kept): (To, Ulid),
    merged: Ulid,
) -> laravel::Result<String> {
    tenancy::within(company, async |tx| {
        let found = match to {
            To::Contact => db::query!(
                tx,
                "SELECT name, NULL::text AS code FROM contacts
                 WHERE id = {merged} AND merged_into = {kept} AND erased_at IS NULL FOR UPDATE"
            ),
            To::Project => db::query!(
                tx,
                "SELECT name, code FROM projects WHERE id = {merged} AND merged_into = {kept} FOR UPDATE"
            ),
        }
        .select_one_as::<(String, Option<String>)>()
        .await?;
        let Some((name, code)) = found else {
            laravel::abort!(404)
        };
        if let Some(code) = &code
            && let Some(holder) = projects::code_holder(tx, company, code, merged).await?
        {
            invalid!(merged => format!("“{holder}” has the code {code} now. Change that first, then undo the merge."));
        }
        match to {
            To::Contact => db::query!(
                tx,
                "UPDATE contacts SET merged_into = NULL, deleted_at = NULL, deleted_by = NULL, updated_at = now()
                 WHERE id = {merged}"
            ),
            To::Project => db::query!(
                tx,
                "UPDATE projects SET merged_into = NULL, deleted_at = NULL, deleted_by = NULL, updated_at = now(),
                                     revision = revision + 1
                 WHERE id = {merged}"
            ),
        }
        .update()
        .await?;
        let event = Event::Merged {
            to,
            kept,
            merged,
            undone: true,
        };
        activity::record(tx, company, Some(actor), &event).await?;
        Ok(name)
    })
    .await
}
