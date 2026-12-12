//! The company guard: every company-scoped query runs inside [`within`].
//!
//! `within` opens a transaction (a savepoint when one is already open), sets
//! the company for that transaction only, and drops to the restricted
//! `recordant_app` role so PostgreSQL's row-level security policies apply even
//! when the pool connected as a more powerful user. Both settings are
//! transaction-local, so they can never leak to the next request on the same
//! pooled connection.

use laravel::db::{self, Transaction};
use laravel::str::Ulid;

/// Run `callback` with row-level security bound to `company_id`.
///
/// # Errors
///
/// Returns the callback's error after rolling its writes back.
pub async fn within<T>(
    company_id: Ulid,
    callback: impl AsyncFnOnce(&mut Transaction<'_>) -> laravel::Result<T>,
) -> laravel::Result<T> {
    db::transaction(async move |tx| {
        let company = company_id.to_string();
        db::query!(
            tx,
            "SELECT set_config('app.company_id', {company}::text, true)"
        )
        .select()
        .await?;
        db::query!(tx, "SET LOCAL ROLE recordant_app")
            .statement()
            .await?;

        let result = callback(tx).await?;

        // Put the enclosing transaction back as it was (matters for nested use).
        db::query!(tx, "SET LOCAL ROLE NONE").statement().await?;
        db::query!(tx, "SELECT set_config('app.company_id', '', true)")
            .select()
            .await?;

        Ok(result)
    })
    .await
}

/// Run `first` with no company set, then `then` inside [`within`] `company`,
/// all in one transaction. For a new person accepting an invitation (W1.4,
/// D-145): their account must exist before they can join, and inside the
/// company only its members are visible, so it is created first; if joining
/// fails, the account is rolled back with it.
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
        None => laravel::abort!(403, "You don't belong to a company yet."),
    }
}

/// The company [`current_company`] would choose, without storing it or
/// failing: `None` when the user belongs to no company.
///
/// # Errors
///
/// Returns the query's error.
pub async fn chosen_company(
    session: &laravel::prelude::Session,
    user_id: i64,
) -> laravel::Result<Option<Ulid>> {
    let companies = company_ids_for(user_id).await?;
    Ok(session
        .get::<Ulid>(CURRENT_COMPANY)
        .filter(|id| companies.contains(id))
        .or_else(|| companies.first().copied()))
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

/// The name of the company the user is working in, for the sidebar (D-142):
/// `None` for someone with no company, such as our staff. Read here for the
/// same reason as [`idle_minutes`].
///
/// # Errors
///
/// Returns the query's error.
pub async fn company_name(
    session: &laravel::prelude::Session,
    user_id: i64,
) -> laravel::Result<Option<String>> {
    let Some(company) = chosen_company(session, user_id).await? else {
        return Ok(None);
    };
    within(company, async |tx| {
        db::query!(tx, "SELECT name FROM companies WHERE id = {company}")
            .scalar()
            .await
    })
    .await
}
