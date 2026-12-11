//! Recovery codes (W1.6, D-144): the way back in when a person loses their
//! phone or passkey.
//!
//! Each person gets ten codes of ten characters, written in two groups
//! (`k7m2p-x9q4t`) from an alphabet without look-alike characters. The
//! database keeps only a keyed hash of each code (HMAC-SHA-256 with the app
//! key), so a copy of the table does not give anyone a way in. A code works
//! once: using it marks it used in the same statement that checks it.

use hmac::{Hmac, Mac};
use laravel::db;
use laravel::str;
use sha2::Sha256;

use crate::reentry::Reentered;

/// How many codes a person gets.
pub const COUNT: usize = 10;

/// At this many unused codes or fewer, the Account page warns.
pub const FEW: i64 = 3;

/// Lower-case letters and digits, without `i`, `l`, `o`, `0` and `1`.
const ALPHABET: &str = "abcdefghjkmnpqrstuvwxyz23456789";
const LENGTH: usize = 10;

/// Ten new codes, as the person should write them down.
pub fn new_codes() -> Vec<String> {
    (0..COUNT).map(|_| new_code()).collect()
}

fn new_code() -> String {
    // Keeping only the characters of our alphabet from the framework's secure
    // random letters and digits leaves each of them equally likely.
    let mut chars = String::with_capacity(LENGTH);
    while chars.len() < LENGTH {
        chars.extend(
            str::random(32)
                .chars()
                .filter(|c| ALPHABET.contains(*c))
                .take(LENGTH - chars.len()),
        );
    }

    format!("{}-{}", &chars[..LENGTH / 2], &chars[LENGTH / 2..])
}

/// A code as typed, without spaces or hyphens and in lower case.
pub fn normalise(input: &str) -> String {
    input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .flat_map(char::to_lowercase)
        .collect()
}

/// The stored hash of `code` under `key`.
fn hash_with(key: &str, code: &str) -> laravel::Result<String> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes())
        .map_err(|_| laravel::Error::msg("the app key cannot key a recovery code hash"))?;
    mac.update(normalise(code).as_bytes());

    Ok(hex::encode(mac.finalize().into_bytes()))
}

fn current_key() -> laravel::Result<String> {
    laravel::config()
        .app
        .key
        .clone()
        .ok_or_else(|| laravel::Error::msg("APP_KEY is not set"))
}

/// The hash of `code` under the current key, as stored.
pub fn hash(code: &str) -> laravel::Result<String> {
    hash_with(&current_key()?, code)
}

/// The hashes `code` may be stored under: the current key first, then each
/// key in `APP_PREVIOUS_KEYS`, so rotating the key keeps codes working.
fn candidate_hashes(code: &str) -> laravel::Result<Vec<String>> {
    let config = laravel::config();
    std::iter::once(current_key()?)
        .chain(config.app.previous_keys.iter().cloned())
        .map(|key| hash_with(&key, code))
        .collect()
}

struct Row {
    user_id: i64,
    code_hash: String,
}

/// Give `user_id` ten new codes, replacing any they had, in one statement.
/// Returns the codes to show; they are not kept anywhere else. Making new
/// codes is a dangerous action: it takes a password re-entry (D-143, D-144).
pub async fn replace(_reentered: &Reentered, user_id: i64) -> laravel::Result<Vec<String>> {
    let codes = new_codes();
    store(user_id, &codes).await?;

    Ok(codes)
}

/// Store `codes` for `user_id` in place of any they had, in one statement.
/// Only sign-in calls this, with codes it has just shown.
pub(crate) async fn store(user_id: i64, codes: &[String]) -> laravel::Result<()> {
    let rows = codes
        .iter()
        .map(|code| {
            Ok(Row {
                user_id,
                code_hash: hash(code)?,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    db::query!(
        "WITH gone AS (DELETE FROM recovery_codes WHERE user_id = {user_id})
         INSERT INTO recovery_codes (user_id, code_hash) VALUES {...rows(user_id, code_hash)}"
    )
    .insert()
    .await?;

    Ok(())
}

/// Use `code` for `user_id`: true if it was one of their unused codes, which
/// is now used. Two requests with the same code cannot both succeed.
pub async fn consume(user_id: i64, code: &str) -> laravel::Result<bool> {
    if normalise(code).len() != LENGTH {
        return Ok(false);
    }
    let hashes = candidate_hashes(code)?;

    let used = db::query!(
        "UPDATE recovery_codes SET used_at = now()
         WHERE user_id = {user_id} AND code_hash IN ({...hashes}) AND used_at IS NULL"
    )
    .update()
    .await?;

    Ok(used > 0)
}

/// How many unused codes `user_id` has left.
pub async fn remaining(user_id: i64) -> laravel::Result<i64> {
    Ok(db::query!(
        "SELECT count(*) FROM recovery_codes WHERE user_id = {user_id} AND used_at IS NULL"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or_default())
}

/// Whether `user_id` was ever given codes (used or not).
pub async fn has_any(user_id: i64) -> laravel::Result<bool> {
    Ok(
        db::query!("SELECT EXISTS (SELECT 1 FROM recovery_codes WHERE user_id = {user_id})")
            .scalar::<bool>()
            .await?
            .unwrap_or_default(),
    )
}
