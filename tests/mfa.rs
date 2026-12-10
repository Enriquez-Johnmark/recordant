//! The authenticator-code rules in `src/mfa.rs`, tested directly (no requests).

use app::mfa;
use laravel::testing::prelude::*;

/// A fixed moment, so the tests do not depend on the clock.
const NOW: u64 = 1_800_000_000;

#[laravel::test]
fn a_corrupt_secret_is_an_error_never_a_pass() {
    assert!(mfa::verify("not base32 !!", "000000", None, NOW).is_err());
    assert!(mfa::code_at("not base32 !!", NOW).is_err());
    assert!(mfa::qr_data_url("not base32 !!", "alice@acme.test").is_err());
}

#[laravel::test]
fn a_code_is_accepted_once_and_never_for_an_older_step() -> laravel::Result<()> {
    let secret = mfa::new_secret();
    let code = mfa::code_at(&secret, NOW)?;

    let step = mfa::verify(&secret, &code, None, NOW)?.expect("the current code is accepted");
    assert_eq!(
        mfa::verify(&secret, &code, Some(step), NOW)?,
        None,
        "same step twice"
    );
    assert_eq!(
        mfa::verify(&secret, &code, Some(step + 1), NOW)?,
        None,
        "older than the last step"
    );
    assert_eq!(
        mfa::verify(&secret, &code, Some(step - 1), NOW)?,
        Some(step)
    );

    Ok(())
}

#[laravel::test]
fn old_codes_and_other_secrets_are_refused() -> laravel::Result<()> {
    let secret = mfa::new_secret();

    // A code from a few minutes ago no longer works.
    let old = mfa::code_at(&secret, NOW - 300)?;
    assert_eq!(mfa::verify(&secret, &old, None, NOW)?, None);

    // Another person's secret gives another code.
    let other = mfa::code_at(&mfa::new_secret(), NOW)?;
    let mine = mfa::code_at(&secret, NOW)?;
    if other != mine {
        assert_eq!(mfa::verify(&secret, &other, None, NOW)?, None);
    }

    // Wrong shapes are refused, not errors.
    for code in ["", "12345", "1234567", "abcdef", "00000O"] {
        assert_eq!(mfa::verify(&secret, code, None, NOW)?, None, "{code:?}");
    }

    Ok(())
}

#[laravel::test]
fn spaces_in_a_typed_code_are_ignored() -> laravel::Result<()> {
    let secret = mfa::new_secret();
    let code = mfa::code_at(&secret, NOW)?;
    let spaced = format!("{} {}", &code[..3], &code[3..]);

    assert!(mfa::verify(&secret, &spaced, None, NOW)?.is_some());

    Ok(())
}

#[laravel::test]
fn secrets_are_stored_encrypted(_app: Application) -> laravel::Result<()> {
    let secret = mfa::new_secret();
    let stored = mfa::encrypt(&secret)?;

    assert!(!stored.contains(&secret));
    assert_eq!(mfa::decrypt(&stored)?, secret);
    assert!(mfa::decrypt("tampered").is_err());

    Ok(())
}

#[laravel::test]
fn the_enrolment_qr_code_is_a_png_data_url() -> laravel::Result<()> {
    let url = mfa::qr_data_url(&mfa::new_secret(), "alice@acme.test")?;
    assert!(url.starts_with("data:image/png;base64,"));

    Ok(())
}
