//! Lockout and slow-down for sign-in (W1.3, D-138).
//!
//! Three limits, all counting failures only:
//! - per address and IP address: 5 a minute, so one client slows down;
//! - per IP address: 100 an hour across every address, against one client
//!   trying many accounts;
//! - per address: 10 within 15 minutes lock the address for 15 minutes,
//!   from every IP address, against many clients trying one account.
//!
//! Wrong passwords and wrong authenticator codes both count. Everything is
//! keyed by the address as typed (lower case), never by whether it has an
//! account, so an unknown address is slowed and locked exactly like a real
//! one and the answers do not tell them apart. A password reset lifts the
//! lock. The counters live in the cache, which is the database store outside
//! development (`CACHE_STORE`), so they hold across servers and restarts.

use laravel::cache;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit, TooManyAttempts};

/// Failures on one address that lock it.
pub const ACCOUNT_FAILURES: i64 = 10;
/// Minutes in which those failures must fall, and minutes the lock lasts.
pub const LOCK_MINUTES: i64 = 15;
/// Shown while an address is locked, whether or not it has an account.
pub const LOCKED: &str = "Too many failed attempts. Sign-in for this address is paused for 15 minutes. You can reset your password to sign in sooner.";

fn per_client() -> Limit {
    Limit::per_minute(5)
}

fn per_ip() -> Limit {
    Limit::per_hour(100)
}

fn client_key(email: &str, ip: &str) -> String {
    format!("sign-in:{email}|{ip}")
}

fn ip_key(ip: &str) -> String {
    format!("sign-in-ip:{ip}")
}

fn failures_key(email: &str) -> String {
    format!("sign-in-failures:{email}")
}

fn lock_key(email: &str) -> String {
    format!("sign-in-lock:{email}")
}

/// Whether sign-in for `email` is locked.
///
/// # Errors
///
/// Returns the cache's error.
pub async fn locked(email: &str) -> laravel::Result<bool> {
    cache::has(&lock_key(email)).await
}

/// Before checking a password or code: `Err(TooManyAttempts)` while this
/// client or this IP address has used up its failures.
///
/// # Errors
///
/// Returns the cache's error.
pub async fn check(email: &str, ip: &str) -> laravel::Result<Result<(), TooManyAttempts>> {
    if let Err(limited) = rate_limit::check(&client_key(email, ip), per_client()).await? {
        return Ok(Err(limited));
    }
    Ok(rate_limit::check(&ip_key(ip), per_ip()).await?.map(|_| ()))
}

/// Count a failed password or code. Returns `true` when this failure locked
/// the address.
///
/// # Errors
///
/// Returns the cache's error.
pub async fn failed(email: &str, ip: &str) -> laravel::Result<bool> {
    rate_limit::hit(&client_key(email, ip), per_client()).await?;
    rate_limit::hit(&ip_key(ip), per_ip()).await?;

    let failures = cache::increment_or_add(&failures_key(email), 1, LOCK_MINUTES.minutes()).await?;
    if failures < ACCOUNT_FAILURES {
        return Ok(false);
    }

    cache::put(&lock_key(email), true, LOCK_MINUTES.minutes()).await?;
    cache::forget(&failures_key(email)).await?;
    Ok(true)
}

/// A password step passed: this client starts afresh. The address's count
/// and the IP address's count stay, so success on one account does not
/// excuse failures on others.
///
/// # Errors
///
/// Returns the cache's error.
pub async fn passed(email: &str, ip: &str) -> laravel::Result<()> {
    rate_limit::clear(&client_key(email, ip)).await
}

/// Signed in through every step: the address's failures are forgotten.
///
/// # Errors
///
/// Returns the cache's error.
pub async fn signed_in(email: &str) -> laravel::Result<()> {
    cache::forget(&failures_key(email)).await?;
    Ok(())
}

/// After a password reset: the owner of the mailbox lifts the lock.
///
/// # Errors
///
/// Returns the cache's error.
pub async fn unlock(email: &str) -> laravel::Result<()> {
    cache::forget(&lock_key(email)).await?;
    cache::forget(&failures_key(email)).await?;
    Ok(())
}
