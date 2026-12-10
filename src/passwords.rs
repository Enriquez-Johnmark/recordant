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
/// lines have a count of 0).
fn count_in(body: &str, suffix: &str) -> u64 {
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
            return Err(field.reject(
                "The password must not contain your email address or the name Recordant.",
            ));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_answer_is_read_by_suffix() {
        let body = "0018A45C4D1DEF81644B54AB7F969B88D65:1\r\n\
                    00D4F6E8FA6EECAD2A3AA415EEC418D38EC:0\r\n\
                    011053FD0102E94D6AE2F8B83D76FAF94F6:13\r\n";

        assert_eq!(count_in(body, "011053fd0102e94d6ae2f8b83d76faf94f6"), 13);
        assert_eq!(count_in(body, "00D4F6E8FA6EECAD2A3AA415EEC418D38EC"), 0);
        assert_eq!(count_in(body, "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF"), 0);
    }

    #[test]
    fn common_passwords_are_found_whatever_their_case() {
        assert!(is_common("qwertyuiop123"));
        assert!(is_common("QwertyUIOP123"));
        assert!(!is_common("violet tractor sings quietly"));
    }

    #[test]
    fn the_account_and_the_app_are_not_passwords() {
        assert!(mentions_the_account(
            "maria.santos-2026!",
            Some("Maria.Santos@acme.ph")
        ));
        assert!(mentions_the_account("MyRecordantLogin", None));
        assert!(!mentions_the_account(
            "violet tractor sings",
            Some("ana@acme.ph")
        ));
        // A very short name would refuse too much.
        assert!(!mentions_the_account(
            "anaconda tractor sings",
            Some("ana@acme.ph")
        ));
    }
}
