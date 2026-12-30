//! The company guard: every company-scoped query runs inside [`within`].
//!
//! `within` opens a transaction (a savepoint when one is already open), sets
//! the company for that transaction only, and drops to the restricted
//! `recordant_app` role so PostgreSQL's row-level security policies apply even
//! when the pool connected as a more powerful user. Both settings are
//! transaction-local, so they can never leak to the next request on the same
//! pooled connection.
//!
//! The jobs of the processing server run inside [`within_for_worker`], the
//! same guard with that server's own role.
//!
//! While someone of our staff is in a company (W9.1), PostgreSQL refuses to
//! write in any of its transactions ([`reading`]).

use std::future::Future;

use laravel::db::{self, Transaction};
use laravel::str::Ulid;

use crate::security;
use crate::single_sign_on::{self, Required};
use crate::support;

tokio::task_local! {
    /// Set while a request may only read ([`reading`]).
    static READING: ();
}

/// Run `request` so that no company's transaction in it can write (W9.1,
/// D-234): PostgreSQL refuses, whatever the code asks for. The Activity log
/// alone is still written, by [`within_to_log`].
pub async fn reading<T>(request: impl Future<Output = T>) -> T {
    READING.scope((), request).await
}

/// Whether this request may only read.
#[must_use]
pub fn is_reading() -> bool {
    READING.try_with(|()| ()).is_ok()
}

/// Run `callback` with row-level security bound to `company_id`.
///
/// # Errors
///
/// Returns the callback's error after rolling its writes back.
pub async fn within<T>(
    company_id: Ulid,
    callback: impl AsyncFnOnce(&mut Transaction<'_>) -> laravel::Result<T>,
) -> laravel::Result<T> {
    guarded(company_id, Role::App, is_reading(), callback).await
}

/// [`within`] for an entry of the Activity log that says who looks at what,
/// which is written for someone who may only read too ([`reading`]).
///
/// # Errors
///
/// Returns the callback's error after rolling its writes back.
pub(crate) async fn within_to_log<T>(
    company_id: Ulid,
    callback: impl AsyncFnOnce(&mut Transaction<'_>) -> laravel::Result<T>,
) -> laravel::Result<T> {
    guarded(company_id, Role::App, false, callback).await
}

/// The same, as `recordant_worker` (W3.5, D-189): for the jobs of the
/// processing server, which logs in as that role and cannot take the app's.
/// They run as it on every machine and in every test, so a right it lacks is
/// missed there and not first in production.
///
/// # Errors
///
/// Returns the callback's error after rolling its writes back.
pub async fn within_for_worker<T>(
    company_id: Ulid,
    callback: impl AsyncFnOnce(&mut Transaction<'_>) -> laravel::Result<T>,
) -> laravel::Result<T> {
    guarded(company_id, Role::Worker, false, callback).await
}

/// Whose rights a company's transaction has.
#[derive(Clone, Copy)]
enum Role {
    App,
    Worker,
}

async fn guarded<T>(
    company_id: Ulid,
    role: Role,
    reads: bool,
    callback: impl AsyncFnOnce(&mut Transaction<'_>) -> laravel::Result<T>,
) -> laravel::Result<T> {
    db::transaction(async move |tx| {
        let company = company_id.to_string();
        // One company has a hundred thousand Documents and the next has ten,
        // so each query is planned for the values it is asked with, never
        // once for any; and none is compiled first, which takes longer than
        // running it (Q5, D-174).
        db::query!(
            tx,
            "SELECT set_config('app.company_id', {company}::text, true),
                    set_config('plan_cache_mode', 'force_custom_plan', true),
                    set_config('jit', 'off', true)"
        )
        .select()
        .await?;
        match role {
            Role::App => db::query!(tx, "SET LOCAL ROLE recordant_app"),
            Role::Worker => db::query!(tx, "SET LOCAL ROLE recordant_worker"),
        }
        .statement()
        .await?;
        if reads {
            db::query!(tx, "SET LOCAL transaction_read_only = on")
                .statement()
                .await?;
        }

        let result = callback(tx).await?;

        // Link the Activity log entries this wrote to the company's hash
        // chain (W5.1, D-161). Last of all: from here to the commit, others
        // who write to this company's log wait.
        if !reads {
            db::query!(tx, "SELECT chain_new_entries()")
                .select()
                .await?;
        }
        // Put the enclosing transaction back as it was (matters for nested use).
        db::query!(
            tx,
            "SELECT set_config('role', 'none', true), set_config('app.company_id', '', true),
                    set_config('app.restoring', '', true)"
        )
        .select()
        .await?;

        Ok(result)
    })
    .await
}

/// For what follows a restore from backup, in this transaction alone (W7.4):
/// what was deleted goes again, also from a company that is leaving and
/// otherwise read-only, or whose contract had not ended yet at the backup
/// (W7.3, D-200).
///
/// # Errors
///
/// Returns the database's error.
pub async fn while_restoring(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    db::query!(tx, "SELECT set_config('app.restoring', 'on', true)")
        .select()
        .await?;
    Ok(())
}

/// Run `first` with no company set, then `then` inside [`within`] `company`,
/// all in one transaction. For a new person accepting an invitation (W1.4,
/// D-145): their account must exist before they can join, and inside the
/// company only its members are visible, so it is created first; if joining
/// fails, the account is rolled back with it. A company that leaves empties
/// its people's accounts this way, for the same reason (D-261).
///
/// # Errors
///
/// Returns either callback's error after rolling everything back.
pub async fn before_joining<A, T>(
    company_id: Ulid,
    first: impl AsyncFnOnce(&mut Transaction<'_>) -> laravel::Result<A>,
    then: impl AsyncFnOnce(&mut Transaction<'_>, A) -> laravel::Result<T>,
) -> laravel::Result<T> {
    db::transaction(async move |tx| {
        let made = first(tx).await?;
        // A savepoint inside this transaction (see `within`).
        within(company_id, async move |tx| then(tx, made).await).await
    })
    .await
}

/// The companies a user belongs to, read without a company set. Memberships
/// are company-scoped, so this goes through a security-definer lookup.
///
/// # Errors
///
/// Returns an error when the query fails.
pub async fn company_ids_for(user_id: i64) -> laravel::Result<Vec<Ulid>> {
    let rows = db::query!("SELECT company_id FROM user_company_ids({user_id})")
        .select()
        .await?;

    rows.iter()
        .map(|row| row.try_get::<Ulid>("company_id"))
        .collect()
}

/// One of a person's active companies, and what it requires of a session
/// (W15.8, D-221).
struct Asking {
    named: Named,
    required: Option<Required>,
}

/// The person's active companies with what each requires, the one they used
/// last first.
async fn asking(user_id: i64) -> laravel::Result<Vec<Asking>> {
    let rows = db::query!(
        "SELECT company_id, name, provider, organisation FROM user_company_sign_in({user_id})"
    )
    .select()
    .await?;
    rows.iter()
        .map(|row| {
            let provider: Option<String> = row.try_get("provider")?;
            Ok(Asking {
                named: Named {
                    id: row.try_get("company_id")?,
                    name: row.try_get("name")?,
                },
                required: Required::read(provider.as_deref(), row.try_get("organisation")?),
            })
        })
        .collect()
}

/// The companies this session may work in: the person's active ones, without
/// those that require another way of signing in (W15.8, D-221); for our staff
/// the one they were let into, while that lasts (W9.1, D-234).
async fn open_to(session: &laravel::prelude::Session, user_id: i64) -> laravel::Result<Vec<Ulid>> {
    if let Some(visit) = support::visit(session, user_id).await? {
        return Ok(vec![visit.company.id]);
    }
    let with = single_sign_on::of(session);
    let companies = asking(user_id).await?.into_iter();
    Ok(companies
        .filter(|one| {
            one.required
                .as_ref()
                .is_none_or(|asked| asked.met_by(with.as_ref()))
        })
        .map(|one| one.named.id)
        .collect())
}

/// What someone who signed in with `with`, none for a password, is told when
/// every company of theirs requires another way (W15.8, D-221). None when
/// there is one they can work in, or none at all.
///
/// # Errors
///
/// Returns the query's error.
pub async fn shut_to(
    user_id: i64,
    with: Option<&single_sign_on::With>,
) -> laravel::Result<Option<String>> {
    let mut first = None;
    for one in asking(user_id).await? {
        match one.required {
            Some(asked) if !asked.met_by(with) => {
                first.get_or_insert_with(|| asked.said(&one.named.name));
            }
            _ => return Ok(None),
        }
    }
    Ok(first)
}

/// What the person is told of `company`, one of theirs, when it requires
/// another way of signing in than this session's (W15.8, D-221).
///
/// # Errors
///
/// Returns the query's error.
pub async fn asks_otherwise(
    session: &laravel::prelude::Session,
    user_id: i64,
    company: Ulid,
) -> laravel::Result<Option<String>> {
    let with = single_sign_on::of(session);
    let companies = asking(user_id).await?.into_iter();
    Ok(companies
        .filter(|one| one.named.id == company)
        .find_map(|one| {
            let asked = one.required.filter(|asked| !asked.met_by(with.as_ref()))?;
            Some(asked.said(&one.named.name))
        }))
}

/// What a person whose companies are all suspended is told (W1.1).
pub const SUSPENDED: &str = "Your company's account is suspended, so you cannot sign in. Your company's administrator can contact us.";

/// Whether every company the user belongs to is suspended (W1.1). False for
/// someone who belongs to no company, such as our staff.
///
/// # Errors
///
/// Returns the query's error.
pub async fn is_suspended(user_id: i64) -> laravel::Result<bool> {
    let suspended: Option<bool> = db::query!("SELECT user_is_suspended({user_id})")
        .scalar()
        .await?;
    Ok(suspended.unwrap_or(false))
}

/// What someone deactivated in every company they belonged to is told (W7.1,
/// D-165).
pub const DEACTIVATED: &str = "Your access has been turned off, so you cannot sign in. Your company's administrator can turn it on again.";

/// Whether the user belonged to a company and is deactivated in every one of
/// theirs (W7.1). False for someone who never belonged to any.
///
/// # Errors
///
/// Returns the query's error.
pub async fn is_deactivated(user_id: i64) -> laravel::Result<bool> {
    let deactivated: Option<bool> = db::query!("SELECT user_is_deactivated({user_id})")
        .scalar()
        .await?;
    Ok(deactivated.unwrap_or(false))
}

const CURRENT_COMPANY: &str = "company_id";

/// The company the signed-in user is working in: the one stored in the
/// session if they still belong to it, else their first. Suspended companies
/// do not count (W1.1). Fails with 403 when they belong to none.
///
/// # Errors
///
/// Returns 403 when the user has no company, or the query's error.
pub async fn current_company(
    session: &laravel::prelude::Session,
    user_id: i64,
) -> laravel::Result<Ulid> {
    match chosen_company(session, user_id).await? {
        Some(company) => {
            session.put(CURRENT_COMPANY, company);
            Ok(company)
        }
        None if is_suspended(user_id).await? => laravel::abort!(403, SUSPENDED),
        None if is_deactivated(user_id).await? => laravel::abort!(403, DEACTIVATED),
        None => {
            let with = single_sign_on::of(session);
            match shut_to(user_id, with.as_ref()).await? {
                Some(asked) => laravel::abort!(403, asked),
                None => laravel::abort!(403, "You don't belong to a company yet."),
            }
        }
    }
}

/// The company the user works in, without failing: `None` when they belong
/// to no active company. A first choice is kept in the session, so a company
/// the person joins later never takes its place without a switch (W1.5,
/// D-146). A stored company that is no longer available is left for
/// [`move_off_unavailable`], which says why the person moved.
///
/// # Errors
///
/// Returns the query's error.
pub async fn chosen_company(
    session: &laravel::prelude::Session,
    user_id: i64,
) -> laravel::Result<Option<Ulid>> {
    let companies = open_to(session, user_id).await?;
    let stored = session.get::<Ulid>(CURRENT_COMPANY);
    let chosen = stored
        .filter(|id| companies.contains(id))
        .or_else(|| companies.first().copied());
    if let (None, Some(company)) = (stored, chosen) {
        session.put(CURRENT_COMPANY, company);
    }
    Ok(chosen)
}

/// The shorter idle time, in minutes, of the company the user is working in
/// (W1.7, D-141): `None` for the standard 60 minutes, and for someone with no
/// company, such as our staff. Read here because only the guard chooses the
/// company without an ability check, and every signed-in page needs this.
///
/// # Errors
///
/// Returns the query's error.
pub async fn idle_minutes(
    session: &laravel::prelude::Session,
    user_id: i64,
) -> laravel::Result<Option<u64>> {
    let Some(company) = chosen_company(session, user_id).await? else {
        return Ok(None);
    };
    // No row, or no shorter time set: both read as `None`.
    let minutes: Option<Option<i16>> = within(company, async |tx| {
        db::query!(
            tx,
            "SELECT idle_minutes FROM companies WHERE id = {company}"
        )
        .scalar()
        .await
    })
    .await?;
    Ok(minutes
        .flatten()
        .and_then(|minutes| u64::try_from(minutes).ok()))
}

/// One of a person's companies, as the switcher names it (W1.5, D-146).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, db::FromRow)]
pub struct Named {
    pub id: Ulid,
    pub name: String,
}

/// The person's active companies, by name: the working company and those
/// they may switch to (W1.5, D-146). Read through a narrow lookup, because
/// each company's row is visible only inside that company.
///
/// # Errors
///
/// Returns the query's error.
pub async fn companies_of(user_id: i64) -> laravel::Result<Vec<Named>> {
    let rows = db::query!("SELECT company_id, name FROM user_companies({user_id})")
        .select()
        .await?;
    rows.iter()
        .map(|row| {
            Ok(Named {
                id: row.try_get("company_id")?,
                name: row.try_get("name")?,
            })
        })
        .collect()
}

/// The company being worked in and the person's other active companies, for
/// the sidebar and its switcher (D-142, D-146): `None` for someone with no
/// company, such as our staff. Read here for the same reason as
/// [`idle_minutes`].
///
/// # Errors
///
/// Returns the query's error.
pub async fn working(
    session: &laravel::prelude::Session,
    user_id: i64,
) -> laravel::Result<Option<(Named, Vec<Named>)>> {
    if let Some(visit) = support::visit(session, user_id).await? {
        return Ok(Some((visit.company, Vec::new())));
    }
    let Some(company) = chosen_company(session, user_id).await? else {
        return Ok(None);
    };
    let (current, others): (Vec<Named>, Vec<Named>) = companies_of(user_id)
        .await?
        .into_iter()
        .partition(|named| named.id == company);
    Ok(current.into_iter().next().map(|current| (current, others)))
}

/// Make `company` the user's working company (W1.5, D-146): kept in the
/// session, and remembered on the membership so that the next sign-in lands
/// there, and named back. `None`, changing nothing, when the user does not
/// belong to it, it is suspended, or it requires another way of signing in
/// (W15.8). Callers have checked the second step first.
///
/// # Errors
///
/// Returns the query's error.
pub async fn switch_to(
    session: &laravel::prelude::Session,
    user_id: i64,
    company: Ulid,
) -> laravel::Result<Option<Named>> {
    if !open_to(session, user_id).await?.contains(&company) {
        return Ok(None);
    }
    let Some(to) = companies_of(user_id)
        .await?
        .into_iter()
        .find(|named| named.id == company)
    else {
        return Ok(None);
    };
    let at = i64::try_from(crate::mfa::now()).unwrap_or(i64::MAX);
    within(company, async |tx| {
        db::query!(
            tx,
            "UPDATE memberships SET last_used_at = to_timestamp({at}) WHERE user_id = {user_id}"
        )
        .update()
        .await
    })
    .await?;
    session.put(CURRENT_COMPANY, company);
    Ok(Some(to))
}

/// Someone of our staff goes into `company` with this session, or out of it
/// again. For `src/support.rs` alone, which asks whether they may.
pub(crate) fn visit(session: &laravel::prelude::Session, company: Ulid) {
    session.put(CURRENT_COMPANY, company);
}

pub(crate) fn end_visit(session: &laravel::prelude::Session) {
    session.forget(CURRENT_COMPANY);
}

/// The person was moved off a company they can no longer work in (W1.5,
/// D-146).
#[derive(Debug)]
pub struct Moved {
    /// The company left, named only when it was suspended.
    pub suspended: Option<String>,
    /// The company left, named when the person was deactivated there (W7.1).
    pub deactivated: Option<String>,
    /// What they are told of the company left when it now requires another
    /// way of signing in (W15.8).
    pub asks: Option<String>,
    /// Where they work now.
    pub to: Named,
}

/// When the company in the session is no longer one of the person's active
/// companies (it was suspended, they were deactivated there, or it requires
/// another way of signing in) and they have another, move them to the one
/// they used last, without a second step: nothing new is reached that the
/// person could not already switch to (D-146).
///
/// # Errors
///
/// Returns an error when a query fails.
pub async fn move_off_unavailable(
    session: &laravel::prelude::Session,
    user_id: i64,
) -> laravel::Result<Option<Moved>> {
    let Some(stored) = session.get::<Ulid>(CURRENT_COMPANY) else {
        return Ok(None);
    };
    let companies = open_to(session, user_id).await?;
    let Some(&next) = companies.first() else {
        // No active company left: pages say why (`current_company`).
        return Ok(None);
    };
    if companies.contains(&stored) {
        return Ok(None);
    }

    let asks = asks_otherwise(session, user_id, stored).await?;
    let (suspended, deactivated) = within(stored, async |tx| {
        let suspended: Option<String> = db::query!(
            tx,
            "SELECT name FROM companies WHERE id = {stored} AND status = 'suspended'"
        )
        .scalar()
        .await?;
        let deactivated: Option<String> = db::query!(
            tx,
            "SELECT c.name FROM companies c JOIN memberships m ON m.company_id = c.id
             WHERE c.id = {stored} AND m.user_id = {user_id} AND m.deactivated_at IS NOT NULL"
        )
        .scalar()
        .await?;
        Ok((suspended, deactivated))
    })
    .await?;
    let Some(to) = switch_to(session, user_id, next).await? else {
        return Ok(None);
    };
    // The move stands whether or not its row is written (D-148).
    security::record_or_report(security::Event::MovedOffUnavailable {
        user: user_id,
        from: stored,
        to: to.id,
    })
    .await;
    Ok(Some(Moved {
        suspended,
        deactivated,
        asks,
        to,
    }))
}
