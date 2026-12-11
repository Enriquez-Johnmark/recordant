//! W1.6 (F1.5, D-144): recovery codes. Ten codes of ten characters without
//! look-alikes; only a keyed hash is stored; each works once, only for its
//! owner; new codes replace the old ones; rotating the app key keeps them
//! working. At the code step a recovery code signs a person in, is slowed
//! and locked out like a wrong app code, and is emailed to its owner.

use app::lockout::LOCKED;
use app::mail::RecoveryCodeUsed;
use app::models::User;
use app::testing::{fixtures, reentered};
use app::{mfa, recovery};
use hmac::{Hmac, Mac};
use laravel::db;
use laravel::mail;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use sha2::Sha256;

const OLD_KEY: &str = "base64:b2xkIGtleSBmb3IgcmVjb3ZlcnkgY29kZSB0ZXN0cyE=";

fn hmac_hex(key: &str, message: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("any key length");
    mac.update(message.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

async fn stored_hashes(user_id: i64) -> laravel::Result<Vec<String>> {
    db::query!("SELECT code_hash FROM recovery_codes WHERE user_id = {user_id} ORDER BY code_hash")
        .select_as::<String>()
        .await
}

#[laravel::test]
async fn codes_are_ten_groups_of_five_and_five_without_look_alikes(
    _app: Application,
) -> laravel::Result<()> {
    let codes = recovery::new_codes();
    assert_eq!(codes.len(), 10);
    let mut distinct = codes.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), 10, "codes repeat: {codes:?}");

    let alphabet = "abcdefghjkmnpqrstuvwxyz23456789";
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..30 {
        for code in recovery::new_codes() {
            let (first, second) = code.split_once('-').expect("two groups");
            assert_eq!((first.len(), second.len()), (5, 5), "{code}");
            for c in first.chars().chain(second.chars()) {
                assert!(alphabet.contains(c), "{c} in {code}");
                seen.insert(c);
            }
        }
    }
    // 3,000 characters: every one of the 31 turns up, so none is dropped.
    assert_eq!(seen.len(), alphabet.len());

    Ok(())
}

#[laravel::test]
async fn only_a_keyed_hash_of_each_code_is_stored(_app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let codes = recovery::replace(&reentered(), ana.id).await?;

    let key = laravel::config().app.key.clone().expect("tests have a key");
    let mut expected: Vec<String> = codes
        .iter()
        .map(|code| hmac_hex(&key, &code.replace('-', "")))
        .collect();
    expected.sort();
    assert_eq!(stored_hashes(ana.id).await?, expected);

    // Not a plain hash anyone could recompute without the key.
    let plain = hex::encode(<Sha256 as sha2::Digest>::digest(codes[0].replace('-', "")));
    assert!(!expected.contains(&plain));

    Ok(())
}

#[laravel::test]
async fn each_code_works_once_and_only_for_its_owner(_app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let ben = fixtures::user("Ben", "ben@example.test").await?;
    let anas = recovery::replace(&reentered(), ana.id).await?;
    let bens = recovery::replace(&reentered(), ben.id).await?;
    assert_eq!(recovery::remaining(ana.id).await?, 10);

    // Ben's code is not Ana's, and nothing else is.
    assert!(!recovery::consume(ana.id, &bens[0]).await?);
    assert!(!recovery::consume(ana.id, "k7m2p-x9q4t").await?);
    assert!(!recovery::consume(ana.id, "").await?);
    assert_eq!(recovery::remaining(ana.id).await?, 10);

    // Typed in capitals with spaces, it still works, once.
    let typed = anas[3].to_uppercase().replace('-', " - ");
    assert!(recovery::consume(ana.id, &typed).await?);
    assert!(!recovery::consume(ana.id, &anas[3]).await?);
    assert_eq!(recovery::remaining(ana.id).await?, 9);

    // Ben's codes are untouched.
    assert_eq!(recovery::remaining(ben.id).await?, 10);
    assert!(recovery::consume(ben.id, &bens[0]).await?);

    Ok(())
}

#[laravel::test]
async fn new_codes_replace_the_old_ones(_app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    assert!(!recovery::has_any(ana.id).await?);
    let old = recovery::replace(&reentered(), ana.id).await?;
    assert!(recovery::consume(ana.id, &old[0]).await?);

    let new = recovery::replace(&reentered(), ana.id).await?;
    assert_eq!(recovery::remaining(ana.id).await?, 10);
    assert_eq!(stored_hashes(ana.id).await?.len(), 10);
    assert!(!recovery::consume(ana.id, &old[1]).await?);
    assert!(recovery::consume(ana.id, &new[1]).await?);
    assert!(recovery::has_any(ana.id).await?);

    Ok(())
}

fn app_after_a_key_rotation() -> Application {
    app::testing::configure()
        .with_envs([("APP_PREVIOUS_KEYS", OLD_KEY)])
        .create()
}

#[laravel::test(app = app_after_a_key_rotation)]
async fn codes_made_under_the_previous_key_still_work(_app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let code = "k7m2p-x9q4t";
    let old_hash = hmac_hex(OLD_KEY, "k7m2px9q4t");
    db::query!("INSERT INTO recovery_codes (user_id, code_hash) VALUES ({ana.id}, {old_hash})")
        .insert()
        .await?;

    assert!(recovery::consume(ana.id, code).await?);
    assert!(!recovery::consume(ana.id, code).await?);

    Ok(())
}

// Signing in with a recovery code, at the code step.

/// Give `user` an authenticator, so the password step leads to the code step.
async fn enrol(user: &User) -> laravel::Result<()> {
    let encrypted = mfa::encrypt(&mfa::new_secret())?;
    db::query!(
        "UPDATE users SET mfa_secret = {encrypted}, mfa_confirmed_at = now() WHERE id = {user.id}"
    )
    .update()
    .await?;
    Ok(())
}

async fn password_step(app: &Application, email: &str) -> TestResponse {
    let step = app
        .post("/login")
        .form([("email", email), ("password", fixtures::PASSWORD)])
        .await;
    step.assert_redirect_to("/login/mfa");
    step
}

async fn use_code(app: &Application, step: &TestResponse, code: &str) -> TestResponse {
    app.post("/login/recovery")
        .with_cookies_from(step)
        .from("/login/mfa")
        .form([("code", code)])
        .await
}

#[laravel::test]
async fn a_recovery_code_signs_in_once_and_the_person_is_emailed(
    app: Application,
) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    enrol(&ana).await?;
    let codes = recovery::replace(&reentered(), ana.id).await?;
    let mail = mail::fake();

    let step = password_step(&app, "ana@example.test").await;
    use_code(&app, &step, &codes[0].to_uppercase())
        .await
        .assert_redirect_to("/inbox")
        .assert_authenticated_as(&ana);

    mail.assert_queued_times::<RecoveryCodeUsed>(1);
    mail.assert_queued_where::<RecoveryCodeUsed>(|sent| {
        sent.has_to("ana@example.test")
            && sent.subject() == "A recovery code was used to sign in to your account"
            && sent.mailable().remaining == 9
            && sent
                .html()
                .is_some_and(|html| html.contains("You have 9 codes left"))
    });
    assert_eq!(recovery::remaining(ana.id).await?, 9);

    // The same code does not work a second time.
    let again = password_step(&app, "ana@example.test").await;
    use_code(&app, &again, &codes[0])
        .await
        .assert_invalid_messages(&[("code", "isn't valid, or it was used already")])
        .assert_guest();
    mail.assert_queued_times::<RecoveryCodeUsed>(1);

    Ok(())
}

#[laravel::test]
async fn a_recovery_code_needs_the_password_step_and_its_owner(
    app: Application,
) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let ben = fixtures::user("Ben", "ben@example.test").await?;
    enrol(&ana).await?;
    let anas = recovery::replace(&reentered(), ana.id).await?;
    let bens = recovery::replace(&reentered(), ben.id).await?;
    let mail = mail::fake();

    // Without the password step, nothing is checked or used.
    app.post("/login/recovery")
        .form([("code", anas[0].as_str())])
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    assert_eq!(recovery::remaining(ana.id).await?, 10);

    // Ben's code does not sign Ana in, and Ben keeps it.
    let step = password_step(&app, "ana@example.test").await;
    use_code(&app, &step, &bens[0])
        .await
        .assert_invalid(&["code"])
        .assert_guest();
    assert_eq!(recovery::remaining(ben.id).await?, 10);
    mail.assert_not_sent::<RecoveryCodeUsed>();

    Ok(())
}

#[laravel::test]
async fn wrong_recovery_codes_are_slowed_and_count_toward_the_lock(
    app: Application,
) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    enrol(&ana).await?;
    let codes = recovery::replace(&reentered(), ana.id).await?;

    // Five wrong codes a minute; the sixth try is refused even when right.
    let step = password_step(&app, "ana@example.test").await;
    for _ in 0..5 {
        use_code(&app, &step, "k7m2p-x9q4t")
            .await
            .assert_invalid(&["code"]);
    }
    use_code(&app, &step, &codes[0])
        .await
        .assert_status(429)
        .assert_guest();

    // Five more a minute later make ten: the address is locked, and the open
    // step refuses even a right code without using it.
    app.travel(61.seconds());
    let step = password_step(&app, "ana@example.test").await;
    for _ in 0..5 {
        use_code(&app, &step, "k7m2p-x9q4t")
            .await
            .assert_invalid(&["code"]);
    }
    use_code(&app, &step, &codes[0])
        .await
        .assert_invalid_messages(&[("code", LOCKED)])
        .assert_guest();
    assert_eq!(recovery::remaining(ana.id).await?, 10);

    Ok(())
}

// New codes after the first second step, shown once.

/// Password and app code for `user`, who has an authenticator `secret`.
async fn both_steps(app: &Application, email: &str, secret: &str) -> TestResponse {
    let step = password_step(app, email).await;
    let code = mfa::code_at(secret, mfa::now()).expect("a code");
    app.post("/login/mfa")
        .with_cookies_from(&step)
        .form([("code", code.as_str())])
        .await
}

async fn enrol_with_secret(user: &User) -> laravel::Result<String> {
    let secret = mfa::new_secret();
    let encrypted = mfa::encrypt(&secret)?;
    db::query!(
        "UPDATE users SET mfa_secret = {encrypted}, mfa_confirmed_at = now() WHERE id = {user.id}"
    )
    .update()
    .await?;
    Ok(secret)
}

fn shown_codes(page: &TestResponse) -> Vec<String> {
    page.assert_inertia()
        .component("auth/RecoveryCodes")
        .prop("codes")
        .and_then(|codes| codes.as_array().cloned())
        .expect("a codes prop")
        .iter()
        .filter_map(|code| code.as_str().map(str::to_owned))
        .collect()
}

#[laravel::test]
async fn new_codes_work_only_once_the_person_says_they_saved_them(
    app: Application,
) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let secret = enrol_with_secret(&ana).await?;

    let passed = both_steps(&app, "ana@example.test", &secret).await;
    passed
        .assert_redirect_to("/mfa/recovery-codes")
        .assert_guest();
    let page = app
        .get("/mfa/recovery-codes")
        .with_cookies_from(&passed)
        .await;
    let codes = shown_codes(&page);
    assert_eq!(codes.len(), 10);
    assert!(
        !recovery::has_any(ana.id).await?,
        "not stored before saving"
    );

    // The tick is required.
    app.post("/mfa/recovery-codes")
        .with_cookies_from(&page)
        .from("/mfa/recovery-codes")
        .form([("saved", "0")])
        .await
        .assert_invalid(&["saved"])
        .assert_guest();

    let saved = app
        .post("/mfa/recovery-codes")
        .with_cookies_from(&page)
        .form([("saved", "1")])
        .await;
    saved
        .assert_redirect_to("/inbox")
        .assert_authenticated_as(&ana);

    // The codes shown are the codes stored, and they are not shown again.
    assert_eq!(recovery::remaining(ana.id).await?, 10);
    assert!(recovery::consume(ana.id, &codes[9]).await?);
    app.travel(31.seconds());
    both_steps(&app, "ana@example.test", &secret)
        .await
        .assert_redirect_to("/inbox");

    Ok(())
}

#[laravel::test]
async fn leaving_without_saving_stores_nothing_and_the_next_sign_in_shows_new_codes(
    app: Application,
) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let secret = enrol_with_secret(&ana).await?;

    let first = both_steps(&app, "ana@example.test", &secret).await;
    let first_codes = shown_codes(
        &app.get("/mfa/recovery-codes")
            .with_cookies_from(&first)
            .await,
    );

    app.travel(31.seconds());
    let second = both_steps(&app, "ana@example.test", &secret).await;
    second.assert_redirect_to("/mfa/recovery-codes");
    let second_codes = shown_codes(
        &app.get("/mfa/recovery-codes")
            .with_cookies_from(&second)
            .await,
    );
    assert_ne!(first_codes, second_codes);
    assert!(!recovery::has_any(ana.id).await?);

    Ok(())
}

#[laravel::test]
async fn the_codes_step_needs_a_passed_second_step_by_the_same_person(
    app: Application,
) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let ben = fixtures::user("Ben", "ben@example.test").await?;
    let secret = enrol_with_secret(&ana).await?;
    enrol_with_secret(&ben).await?;

    // The password alone does not reach it.
    let password = password_step(&app, "ben@example.test").await;
    app.get("/mfa/recovery-codes")
        .with_cookies_from(&password)
        .await
        .assert_redirect_to("/login");
    app.post("/mfa/recovery-codes")
        .with_cookies_from(&password)
        .form([("saved", "1")])
        .await
        .assert_redirect_to("/login")
        .assert_guest();

    // Ana passes her second step; then Ben types his password in the same
    // browser. Ana's passed step does not sign Ben in.
    let anas = both_steps(&app, "ana@example.test", &secret).await;
    anas.assert_redirect_to("/mfa/recovery-codes");
    let bens = app
        .post("/login")
        .with_cookies_from(&anas)
        .form([
            ("email", "ben@example.test"),
            ("password", fixtures::PASSWORD),
        ])
        .await;
    bens.assert_redirect_to("/login/mfa");
    app.get("/mfa/recovery-codes")
        .with_cookies_from(&bens)
        .await
        .assert_redirect_to("/login");
    app.post("/mfa/recovery-codes")
        .with_cookies_from(&bens)
        .form([("saved", "1")])
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    assert!(!recovery::has_any(ben.id).await?);

    // Nor does typing her own password again: the second step starts over.
    app.travel(31.seconds());
    let anas = both_steps(&app, "ana@example.test", &secret).await;
    anas.assert_redirect_to("/mfa/recovery-codes");
    let again = app
        .post("/login")
        .with_cookies_from(&anas)
        .form([
            ("email", "ana@example.test"),
            ("password", fixtures::PASSWORD),
        ])
        .await;
    again.assert_redirect_to("/login/mfa");
    app.post("/mfa/recovery-codes")
        .with_cookies_from(&again)
        .form([("saved", "1")])
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    assert!(!recovery::has_any(ana.id).await?);

    Ok(())
}

#[laravel::test]
async fn there_are_15_minutes_to_save_the_codes(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let secret = enrol_with_secret(&ana).await?;

    let passed = both_steps(&app, "ana@example.test", &secret).await;
    app.travel(14.minutes());
    app.get("/mfa/recovery-codes")
        .with_cookies_from(&passed)
        .await
        .assert_ok();

    app.travel(2.minutes());
    app.post("/mfa/recovery-codes")
        .with_cookies_from(&passed)
        .form([("saved", "1")])
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    assert!(!recovery::has_any(ana.id).await?);

    Ok(())
}

// The Account page: how many are left, and new codes behind a re-entry.

fn codes_prop(page: &TestResponse) -> Option<Vec<String>> {
    page.assert_inertia()
        .prop("new_codes")
        .and_then(|codes| codes.as_array().cloned())
        .map(|codes| {
            codes
                .iter()
                .filter_map(|code| code.as_str().map(str::to_owned))
                .collect()
        })
}

#[laravel::test]
async fn the_account_page_says_how_many_codes_are_left(app: Application) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let device = fixtures::sign_in(&app, &ana, fixtures::PASSWORD).await?;
    let hashes = stored_hashes(ana.id).await?;
    for hash in &hashes[..7] {
        db::query!("UPDATE recovery_codes SET used_at = now() WHERE code_hash = {hash}")
            .update()
            .await?;
    }

    let page = app.get("/account").with_cookies_from(&device).await;
    page.assert_inertia()
        .component("account/Show")
        .equals("two_step.recovery_left", 3)
        .equals("two_step.recovery_total", 10)
        .equals("two_step.recovery_few", 3)
        .has("two_step.app_since")
        .equals("new_codes", serde_json::Value::Null);

    Ok(())
}

#[laravel::test]
async fn new_codes_need_a_reentry_replace_the_old_ones_and_are_shown_once(
    app: Application,
) -> laravel::Result<()> {
    let ana = fixtures::user("Ana", "ana@example.test").await?;
    let ben = fixtures::user("Ben", "ben@example.test").await?;
    let bens = recovery::replace(&reentered(), ben.id).await?;
    let device = fixtures::sign_in(&app, &ana, fixtures::PASSWORD).await?;
    let before = stored_hashes(ana.id).await?;

    // Eleven minutes after sign-in, the password is asked for again.
    app.travel(11.minutes());
    app.post("/account/recovery-codes")
        .with_cookies_from(&device)
        .from("/account")
        .await
        .assert_invalid_messages(&[("reentry", app::reentry::NEEDED)]);
    assert_eq!(stored_hashes(ana.id).await?, before);

    app.post("/confirm-password")
        .with_cookies_from(&device)
        .from("/account")
        .form([("current_password", fixtures::PASSWORD)])
        .await
        .assert_redirect_to("/account");
    let made = app
        .post("/account/recovery-codes")
        .with_cookies_from(&device)
        .from("/account")
        .await;
    made.assert_redirect_to("/account");

    let page = app.get("/account").with_cookies_from(&made).await;
    let codes = codes_prop(&page).expect("the new codes are shown");
    assert_eq!(codes.len(), 10);
    page.assert_inertia()
        .equals("two_step.recovery_left", 10)
        .flash(
            "status",
            "You have ten new recovery codes. Your old codes no longer work.",
        );

    // The old hashes are gone, the new codes work, and Ben's are untouched.
    let after = stored_hashes(ana.id).await?;
    assert!(after.iter().all(|hash| !before.contains(hash)));
    assert!(recovery::consume(ana.id, &codes[0]).await?);
    assert_eq!(recovery::remaining(ben.id).await?, 10);
    assert!(recovery::consume(ben.id, &bens[0]).await?);

    // Shown once.
    let again = app.get("/account").with_cookies_from(&page).await;
    assert_eq!(codes_prop(&again), None);

    Ok(())
}
