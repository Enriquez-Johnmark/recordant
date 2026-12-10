//! W1.3: the rules for a new password, checked without a request or the
//! network. They sit here rather than beside the code so the code holds no
//! password literals (CodeQL's hard-coded credential rule).

use app::passwords::{count_in, is_common, mentions_the_account};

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
