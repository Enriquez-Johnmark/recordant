//! What a new password must be (W1.3, D-138).
//!
//! Every form that sets a password uses the `password` rule, which applies the
//! application's `PasswordRule` (12 to 64 characters, set in `src/app.rs`),
//! followed by [`GoodPassword`]: not one of the most common passwords, not the
//! person's email address or the app's name, and not in a known breach. There
//! are no composition rules and no forced periodic changes (NIST SP 800-63B).

use std::collections::HashSet;
use std::sync::LazyLock;

use laravel::http::client;
use laravel::prelude::*;
use laravel::validation::{Field, RuleError, ValidationRule};
use sha1::{Digest, Sha1};

/// The shortest password accepted. Everyone signs in with a second factor
/// today (D-058); 12 is above the 8 NIST asks for then.
pub const MIN_LENGTH: usize = 12;
/// The longest, so it always fits the hash (bcrypt reads 72 bytes).
pub const MAX_LENGTH: usize = 64;

/// The Pwned Passwords range API. Only the first five characters of the
/// password's SHA-1 leave the server (k-anonymity), with padding so the size
/// of the answer does not hint at the rest.
pub const BREACH_API: &str = "https://api.pwnedpasswords.com/range/";

static COMMON: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    include_str!("../resources/security/common-passwords.txt")
        .lines()
        .collect()
});

/// Whether the password is one of the most common ones, ignoring case.
pub fn is_common(password: &str) -> bool {
    COMMON.contains(password.to_lowercase().as_str())
}

/// What a password that names the account is told. Forms without an email
/// field (a signed-in password change) check the person's own address with
/// [`mentions_the_account`] after validation.
pub const MENTIONS_THE_ACCOUNT: &str =
    "The password must not contain your email address or the name Recordant.";

/// Whether the password contains the app's name or the part of the person's
/// email address before the `@` (when that part has four characters or more).
pub fn mentions_the_account(password: &str, email: Option<&str>) -> bool {
    let password = password.to_lowercase();
    if password.contains("recordant") {
        return true;
    }

    email
        .and_then(|email| email.split('@').next())
        .map(str::to_lowercase)
        .is_some_and(|name| name.chars().count() >= 4 && password.contains(&name))
}

/// How often the password appears in known breaches, or `None` when the
/// breach service did not answer. A password is then judged on the other
/// rules alone: an outage must not stop people resetting their password.
pub async fn times_breached(password: &str) -> Option<u64> {
    let digest = hex::encode_upper(Sha1::digest(password.as_bytes()));
    let (prefix, suffix) = digest.split_at(5);

    let response = client::get(format!("{BREACH_API}{prefix}"))
        .header("add-padding", "true")
        .timeout(3.seconds())
        .ensure_successful()
        .await;

    match response {
        Ok(response) => Some(count_in(&response.text(), suffix)),
        Err(error) => {
            tracing::warn!(%error, "the password breach check did not answer");
            None
        }
    }
}

/// The count for `suffix` in a range answer (`SUFFIX:COUNT` lines; padding
/// lines have a count of 0). Public so `tests/password_rules.rs` can read
/// answers without the network.
pub fn count_in(body: &str, suffix: &str) -> u64 {
    body.lines()
        .filter_map(|line| line.trim().split_once(':'))
        .find(|(candidate, _)| candidate.eq_ignore_ascii_case(suffix))
        .and_then(|(_, count)| count.trim().parse().ok())
        .unwrap_or(0)
}

/// The checks after length: put it after `password` with `bail`, so a short
/// password is never sent to the breach check.
pub struct GoodPassword;

impl ValidationRule for GoodPassword {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let Some(password) = field.value.and_then(|value| value.as_str()) else {
            return Ok(());
        };

        if is_common(password) {
            return Err(field.reject("This password is too common. Choose another."));
        }

        let email = field.get("email").and_then(|value| value.as_str());
        if mentions_the_account(password, email) {
            return Err(field.reject(MENTIONS_THE_ACCOUNT));
        }

        if times_breached(password)
            .await
            .is_some_and(|count| count > 0)
        {
            return Err(field.reject(
                "This password has appeared in a data breach, so attackers will try it. Choose another.",
            ));
        }

        Ok(())
    }
}
