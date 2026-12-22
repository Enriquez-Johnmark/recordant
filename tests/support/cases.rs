//! Generated cases (Q4, D-167): a rule held against many made-up cases, and
//! the smallest one that breaks it.
//!
//! On each push the cases are the same, so a push never fails by chance. The
//! nightly run sets `CASES_SEED` to a new number and `CASES_TIMES` to run
//! more of them; a failure says both, to run it again.

use std::fmt::Debug;

use laravel::db;
use proptest::strategy::{Strategy, ValueTree};
use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

/// How many smaller cases are tried once one fails.
const TRIES: usize = 300;

fn number(name: &str, otherwise: u64) -> u64 {
    match std::env::var(name) {
        Ok(text) => text
            .parse()
            .unwrap_or_else(|_| panic!("{name} is not a number: {text}")),
        Err(_) => otherwise,
    }
}

/// Hold `rule` against `cases` made-up cases.
///
/// # Panics
///
/// When a case breaks it, naming the smallest one found.
pub async fn hold<S>(cases: u64, strategy: S, rule: impl AsyncFn(&S::Value) -> laravel::Result<()>)
where
    S: Strategy,
    S::Value: Debug,
{
    let seed = number("CASES_SEED", 20_261_222);
    let mut bytes = [0; 32];
    bytes[..8].copy_from_slice(&seed.to_le_bytes());
    let rng = TestRng::from_seed(RngAlgorithm::ChaCha, &bytes);
    let mut runner = TestRunner::new_with_rng(Config::default(), rng);
    for case in 1..=cases * number("CASES_TIMES", 1) {
        let mut tree = strategy.new_tree(&mut runner).expect("a case");
        let Err(first) = rule(&tree.current()).await else {
            continue;
        };
        let (mut smallest, mut why) = (tree.current(), first);
        let mut smaller = tree.simplify();
        for _ in 0..TRIES {
            if !smaller {
                break;
            }
            let tried = tree.current();
            smaller = match rule(&tried).await {
                Err(error) => {
                    (smallest, why) = (tried, error);
                    tree.simplify()
                }
                Ok(()) => tree.complicate(),
            };
        }
        panic!("case {case} of seed {seed} breaks it: {why:#}\nsmallest: {smallest:#?}");
    }
}

/// Run one case and put the database back as it was.
pub async fn undone(case: impl AsyncFnOnce() -> laravel::Result<()>) -> laravel::Result<()> {
    let mut held = Ok(());
    let rolled_back: laravel::Result<()> = db::transaction(async |_| {
        held = case().await;
        Err(laravel::Error::msg("undo"))
    })
    .await;
    let error = rolled_back.expect_err("it was not undone").to_string();
    if held.is_ok() {
        assert!(error.contains("undo"), "{error}");
    }
    held
}

/// Fail the case with `what` unless it `holds`.
pub fn ensure(holds: bool, what: impl FnOnce() -> String) -> laravel::Result<()> {
    if holds {
        Ok(())
    } else {
        Err(laravel::Error::msg(what()))
    }
}

/// Whether the app refused `done`: `Ok(false)` when it did it, and the error
/// itself when it is neither, which no case may cause.
pub fn refused<T>(done: laravel::Result<T>) -> laravel::Result<bool> {
    match done {
        Ok(_) => Ok(false),
        Err(error) if error.status().is_client_error() => Ok(true),
        Err(error) => Err(error),
    }
}
