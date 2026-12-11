//! W1.6 (F1.5, D-144): recovery codes. Ten codes of ten characters without
//! look-alikes; only a keyed hash is stored; each works once, only for its
//! owner; new codes replace the old ones; rotating the app key keeps them
//! working.

use app::recovery;
use app::testing::fixtures;
use hmac::{Hmac, Mac};
use laravel::db;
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
    let codes = recovery::replace(ana.id).await?;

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
    let anas = recovery::replace(ana.id).await?;
    let bens = recovery::replace(ben.id).await?;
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
    let old = recovery::replace(ana.id).await?;
    assert!(recovery::consume(ana.id, &old[0]).await?);

    let new = recovery::replace(ana.id).await?;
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
